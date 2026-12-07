use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use reqwest::Method;
use std::sync::Arc;
use std::time::Duration;
use tempfile::TempDir;
use testflinger_api::{
    ApiError, AuthManager, AuthStore, ClientConfig, SecretString, ServerRole, StoredCredentials,
    TestflingerClient, decode_jwt_unverified, safe_hostname,
};
use url::Url;
use wiremock::matchers::{header, method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

fn make_jwt(client_id: &str, role: &str, exp: i64) -> String {
    let header_b64 = URL_SAFE_NO_PAD.encode(r#"{"alg":"HS256","typ":"JWT"}"#);
    let payload = serde_json::json!({
        "permissions": {
            "client_id": client_id,
            "role": role,
        },
        "exp": exp,
    });
    let payload_b64 = URL_SAFE_NO_PAD.encode(payload.to_string());
    format!("{header_b64}.{payload_b64}.signature")
}

#[test]
fn secret_string_redacts_debug_and_display() {
    let secret = SecretString::new("super-secret-value");
    assert_eq!(format!("{secret:?}"), "[REDACTED]");
    assert_eq!(format!("{secret}"), "[REDACTED]");
    assert_eq!(secret.expose(), "super-secret-value");
}

#[test]
fn safe_hostname_matches_testflinger_cli_convention() {
    assert_eq!(
        safe_hostname("testflinger.canonical.com"),
        "testflinger_canonical_com"
    );
    assert_eq!(safe_hostname("my-lab..local"), "my_lab_local");
}

#[test]
fn auth_store_round_trip_and_permissions() {
    let tmp = TempDir::new().unwrap();
    let url = Url::parse("https://testflinger.canonical.com").unwrap();
    let store = AuthStore::with_config_dir(tmp.path(), &url);

    assert!(store.read().unwrap().is_none());

    let creds = StoredCredentials {
        client_id: "alice@example.com".to_owned(),
        refresh_token: SecretString::new("rt-12345"),
    };
    store.write(&creds).unwrap();

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(store.path())
            .unwrap()
            .permissions()
            .mode()
            & 0o777;
        assert_eq!(mode, 0o600);
    }

    let loaded = store.read().unwrap().unwrap();
    assert_eq!(loaded.client_id, "alice@example.com");
    assert_eq!(loaded.refresh_token.expose(), "rt-12345");

    store.clear().unwrap();
    assert!(store.read().unwrap().is_none());
}

#[test]
fn jwt_decoder_handles_known_and_unknown_roles() {
    let admin_jwt = make_jwt("admin@example.com", "admin", 2_000_000_000);
    let claims = decode_jwt_unverified(&admin_jwt).unwrap();
    assert_eq!(claims.client_id.as_deref(), Some("admin@example.com"));
    assert_eq!(claims.role, ServerRole::Admin);
    assert_eq!(claims.exp, Some(2_000_000_000));

    let future_jwt = make_jwt("bob@example.com", "super_auditor", 2_000_000_000);
    let claims = decode_jwt_unverified(&future_jwt).unwrap();
    assert_eq!(claims.role, ServerRole::Unknown("super_auditor".to_owned()));
}

#[tokio::test]
async fn client_credentials_login_and_logout() {
    let server = MockServer::start().await;
    let tmp = TempDir::new().unwrap();
    let jwt = make_jwt("ci-bot", "manager", 2_100_000_000);

    Mock::given(method("POST"))
        .and(path("/v1/oauth2/token"))
        .and(header("authorization", "Basic Y2ktYm90OnNlY3JldC1rZXk="))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "access_token": jwt,
            "refresh_token": "refresh-abc"
        })))
        .expect(1)
        .mount(&server)
        .await;

    let cfg = ClientConfig::new(&server.uri()).unwrap();
    let client = TestflingerClient::with_config_dir(cfg, tmp.path()).unwrap();

    let claims = client
        .auth()
        .login_with_credentials("ci-bot", &SecretString::new("secret-key"))
        .await
        .unwrap();
    assert_eq!(claims.role, ServerRole::Manager);

    let status = client.auth().status().await.unwrap();
    assert!(status.authenticated);
    assert!(status.has_stored_refresh_token);
    assert_eq!(status.client_id.as_deref(), Some("ci-bot"));

    client.auth().logout().await.unwrap();
    let status = client.auth().status().await.unwrap();
    assert!(!status.authenticated);
    assert!(!status.has_stored_refresh_token);
}

#[tokio::test]
async fn oidc_device_flow_handles_pending_slow_down_and_success() {
    let server = MockServer::start().await;
    let tmp = TempDir::new().unwrap();
    let jwt = make_jwt("user@canonical.com", "contributor", 2_200_000_000);

    Mock::given(method("POST"))
        .and(path("/oidc/auth-init"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "verification_uri": "https://login.canonical.com/oauth2/device/verify",
            "user_code": "ABCD-1234",
            "request_id": "req-xyz",
            "interval": 1,
            "expires_in": 30
        })))
        .expect(1)
        .mount(&server)
        .await;

    // First poll: authorization_pending
    Mock::given(method("POST"))
        .and(path("/oidc/auth-poll/req-xyz"))
        .respond_with(ResponseTemplate::new(400).set_body_json(serde_json::json!({
            "error": "authorization_pending"
        })))
        .up_to_n_times(1)
        .mount(&server)
        .await;

    // Second poll: success
    Mock::given(method("POST"))
        .and(path("/oidc/auth-poll/req-xyz"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "access_token": jwt,
            "refresh_token": "oidc-refresh-1"
        })))
        .expect(1)
        .mount(&server)
        .await;

    let cfg = ClientConfig::new(&server.uri()).unwrap();
    let client = TestflingerClient::with_config_dir(cfg, tmp.path()).unwrap();
    let init = client.auth().start_oidc_login().await.unwrap();
    assert_eq!(init.user_code, "ABCD-1234");

    let claims = client.auth().poll_oidc_login(&init).await.unwrap();
    assert_eq!(claims.client_id.as_deref(), Some("user@canonical.com"));
    assert_eq!(claims.role, ServerRole::Contributor);

    let stored = client.auth().store().read().unwrap().unwrap();
    assert_eq!(stored.refresh_token.expose(), "oidc-refresh-1");
}

#[tokio::test]
async fn oidc_404_and_502_not_retried() {
    let server = MockServer::start().await;
    let tmp = TempDir::new().unwrap();

    Mock::given(method("POST"))
        .and(path("/oidc/auth-init"))
        .respond_with(ResponseTemplate::new(404))
        .up_to_n_times(1)
        .mount(&server)
        .await;

    Mock::given(method("POST"))
        .and(path("/oidc/auth-init"))
        .respond_with(ResponseTemplate::new(502).set_body_json(serde_json::json!({
            "message": "IdP down"
        })))
        .expect(1)
        .mount(&server)
        .await;

    let cfg = ClientConfig::new(&server.uri()).unwrap();
    let client = TestflingerClient::with_config_dir(cfg, tmp.path()).unwrap();

    assert!(matches!(
        client.auth().start_oidc_login().await,
        Err(ApiError::OidcUnavailable)
    ));
    assert!(matches!(
        client.auth().start_oidc_login().await,
        Err(ApiError::OidcProviderError(_))
    ));
}

#[tokio::test]
async fn oidc_polling_adopts_external_refresh_token() {
    let server = MockServer::start().await;
    let tmp = TempDir::new().unwrap();
    let jwt = make_jwt("other@canonical.com", "admin", 2_300_000_000);

    Mock::given(method("POST"))
        .and(path("/v1/oauth2/refresh"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "access_token": jwt
        })))
        .expect(1)
        .mount(&server)
        .await;

    let url = Url::parse(&server.uri()).unwrap();
    let store = AuthStore::with_config_dir(tmp.path(), &url);
    let store_writer = store.clone();
    let auth = AuthManager::new(url, reqwest::Client::new(), store)
        .with_watch_step(Duration::from_millis(20));

    let init = testflinger_api::OidcDeviceInit {
        verification_uri: "https://login.example.com".to_owned(),
        verification_uri_complete: None,
        user_code: "CODE".to_owned(),
        request_id: "req-external".to_owned(),
        interval: 2,
        expires_in: 10,
    };

    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_millis(80)).await;
        store_writer
            .write(&StoredCredentials {
                client_id: "other@canonical.com".to_owned(),
                refresh_token: SecretString::new("rotated-by-other-proc"),
            })
            .unwrap();
    });

    let claims = auth.poll_oidc_login(&init).await.unwrap();
    assert_eq!(claims.client_id.as_deref(), Some("other@canonical.com"));
    assert_eq!(claims.role, ServerRole::Admin);
}

#[tokio::test]
async fn concurrent_401_requests_share_single_refresh_and_replay_once() {
    let server = MockServer::start().await;
    let tmp = TempDir::new().unwrap();
    let fresh_jwt = make_jwt("alice@canonical.com", "contributor", 2_500_000_000);

    // Seed auth.conf with a valid refresh token.
    let cfg = ClientConfig::new(&server.uri()).unwrap();
    let client = Arc::new(TestflingerClient::with_config_dir(cfg, tmp.path()).unwrap());
    client
        .auth()
        .store()
        .write(&StoredCredentials {
            client_id: "alice@canonical.com".to_owned(),
            refresh_token: SecretString::new("valid-refresh-token"),
        })
        .unwrap();
    // Seed an expired access token in memory so all concurrent requests hit 401.
    client
        .auth()
        .set_access_token_for_session(SecretString::new("expired-token"))
        .await;

    // Requests with expired-token return 401.
    Mock::given(method("GET"))
        .and(path("/v1/agents/queues"))
        .and(header("authorization", "Bearer expired-token"))
        .respond_with(ResponseTemplate::new(401).set_body_json(serde_json::json!({
            "message": "Token expired"
        })))
        .mount(&server)
        .await;

    // Refresh must be called EXACTLY ONCE despite 5 concurrent 401s.
    Mock::given(method("POST"))
        .and(path("/v1/oauth2/refresh"))
        .respond_with(
            ResponseTemplate::new(200)
                .set_delay(Duration::from_millis(50))
                .set_body_json(serde_json::json!({
                    "access_token": fresh_jwt
                })),
        )
        .expect(1)
        .mount(&server)
        .await;

    // Replayed requests with fresh_jwt return 200.
    Mock::given(method("GET"))
        .and(path("/v1/agents/queues"))
        .and(header(
            "authorization",
            format!("Bearer {fresh_jwt}").as_str(),
        ))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "q1": "Queue 1"
        })))
        .expect(5)
        .mount(&server)
        .await;

    let mut handles = Vec::new();
    for _ in 0..5 {
        let c = Arc::clone(&client);
        handles.push(tokio::spawn(async move {
            let resp = c
                .send_authenticated(Method::GET, |http, base| {
                    Ok(http.get(base.join("/v1/agents/queues")?))
                })
                .await
                .unwrap();
            assert_eq!(resp.status(), 200);
        }));
    }

    for h in handles {
        h.await.unwrap();
    }
}

#[tokio::test]
async fn non_json_403_reports_vpn_blocked() {
    let server = MockServer::start().await;
    let tmp = TempDir::new().unwrap();

    Mock::given(method("GET"))
        .and(path("/v1/agents/queues"))
        .respond_with(ResponseTemplate::new(403).set_body_string("<html>Forbidden by proxy</html>"))
        .mount(&server)
        .await;

    let cfg = ClientConfig::new(&server.uri()).unwrap();
    let client = TestflingerClient::with_config_dir(cfg, tmp.path()).unwrap();
    client
        .auth()
        .set_access_token_for_session(SecretString::new("tok"))
        .await;

    let err = client
        .send_authenticated(Method::GET, |http, base| {
            Ok(http.get(base.join("/v1/agents/queues")?))
        })
        .await
        .unwrap_err();
    assert!(matches!(err, ApiError::VpnBlocked));
}

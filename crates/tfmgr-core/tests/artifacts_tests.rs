use flate2::Compression;
use flate2::write::GzEncoder;
use std::io::Write;
use tar::{Builder, EntryType, Header};
use tempfile::TempDir;
use testflinger_api::{ClientConfig, SecretString, TestflingerClient};
use tfmgr_core::{
    CoreError, ExtractLimits, Storage, download_job_artifacts, extract_archive_safely,
    list_archive_contents, read_artifact_text,
};
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

fn build_tar_gz(entries: &[(&str, &[u8])]) -> Vec<u8> {
    let mut enc = GzEncoder::new(Vec::new(), Compression::default());
    {
        let mut tar = Builder::new(&mut enc);
        for (name, data) in entries {
            let mut header = Header::new_gnu();
            header.set_size(data.len() as u64);
            header.set_mode(0o644);
            header.set_cksum();
            tar.append_data(&mut header, name, *data).unwrap();
        }
        tar.finish().unwrap();
    }
    enc.finish().unwrap()
}

#[tokio::test]
async fn streaming_download_records_sha256_and_handles_404_and_corrupt_gzip() {
    let server = MockServer::start().await;
    let tmp = TempDir::new().unwrap();
    let storage = Storage::open_in_memory().unwrap();

    let good_tar_gz = build_tar_gz(&[("logs/test.log", b"hello artifact\n")]);

    Mock::given(method("GET"))
        .and(path("/v1/result/job-ok/artifact"))
        .respond_with(ResponseTemplate::new(200).set_body_bytes(good_tar_gz.clone()))
        .mount(&server)
        .await;

    Mock::given(method("GET"))
        .and(path("/v1/result/job-none/artifact"))
        .respond_with(ResponseTemplate::new(404))
        .mount(&server)
        .await;

    Mock::given(method("GET"))
        .and(path("/v1/result/job-bad/artifact"))
        .respond_with(ResponseTemplate::new(200).set_body_bytes(b"not-a-gzip".to_vec()))
        .mount(&server)
        .await;

    let cfg = ClientConfig::new(&server.uri()).unwrap();
    let client = TestflingerClient::with_config_dir(cfg, tmp.path()).unwrap();
    client
        .auth()
        .set_access_token_for_session(SecretString::new("jwt"))
        .await;

    let art_root = tmp.path().join("artifacts");

    // 200 valid archive
    let rec = download_job_artifacts(&client, &storage, "job-ok", &art_root)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(rec.size_bytes, good_tar_gz.len() as u64);
    assert_eq!(rec.sha256.len(), 64);

    // List contents without extracting
    let archive_path = std::path::Path::new(&rec.archive_path);
    let listed = list_archive_contents(archive_path).unwrap();
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].path, "logs/test.log");

    // Safe extraction + text viewer
    let extract_dir = tmp.path().join("extracted");
    let extracted =
        extract_archive_safely(archive_path, &extract_dir, &ExtractLimits::default()).unwrap();
    assert_eq!(extracted.len(), 1);
    assert_eq!(
        read_artifact_text(&extracted[0], 1024).unwrap(),
        "hello artifact\n"
    );

    // 404 is Ok(None), not an error
    assert!(
        download_job_artifacts(&client, &storage, "job-none", &art_root)
            .await
            .unwrap()
            .is_none()
    );

    // Corrupt gzip is rejected and .part file cleaned up
    let err = download_job_artifacts(&client, &storage, "job-bad", &art_root)
        .await
        .unwrap_err();
    assert!(matches!(err, CoreError::Artifact(_)));
    assert!(!art_root.join("job-bad/artifacts.tar.gz").exists());
    assert!(!art_root.join("job-bad/artifacts.tar.gz.part").exists());
}

#[test]
fn safe_extraction_rejects_traversal_symlinks_and_limits() {
    let tmp = TempDir::new().unwrap();

    // 1. Symlink entry must be rejected
    let symlink_archive = tmp.path().join("symlink.tar.gz");
    {
        let mut enc = GzEncoder::new(Vec::new(), Compression::default());
        {
            let mut tar = Builder::new(&mut enc);
            let mut header = Header::new_gnu();
            header.set_entry_type(EntryType::Symlink);
            header.set_size(0);
            header.set_cksum();
            tar.append_link(&mut header, "evil-link", "/etc/passwd")
                .unwrap();
            tar.finish().unwrap();
        }
        let bytes = enc.finish().unwrap();
        std::fs::File::create(&symlink_archive)
            .unwrap()
            .write_all(&bytes)
            .unwrap();
    }
    let err = extract_archive_safely(
        &symlink_archive,
        &tmp.path().join("out-sym"),
        &ExtractLimits::default(),
    )
    .unwrap_err();
    assert!(matches!(err, CoreError::Artifact(_)));

    // 2. Size limit exceeded must be rejected
    let big_archive = tmp.path().join("big.tar.gz");
    let bytes = build_tar_gz(&[("a.txt", b"0123456789"), ("b.txt", b"0123456789")]);
    std::fs::write(&big_archive, &bytes).unwrap();

    let err = extract_archive_safely(
        &big_archive,
        &tmp.path().join("out-size"),
        &ExtractLimits {
            max_total_bytes: 15,
            max_file_count: 10,
        },
    )
    .unwrap_err();
    assert!(matches!(err, CoreError::Artifact(_)));

    // 3. File count limit exceeded must be rejected
    let err = extract_archive_safely(
        &big_archive,
        &tmp.path().join("out-count"),
        &ExtractLimits {
            max_total_bytes: 1024,
            max_file_count: 1,
        },
    )
    .unwrap_err();
    assert!(matches!(err, CoreError::Artifact(_)));
}

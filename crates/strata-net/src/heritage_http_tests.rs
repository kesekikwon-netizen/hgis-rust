//! Heritage HTTP curl stdin config & raw binary preservation tests (H-07 / H-08).

#![allow(clippy::unwrap_used, clippy::expect_used)]

use super::*;

/// H-07: URL and POST body must be sent via curl stdin `--config -`, never exposed in CLI args.
#[test]
fn run_curl_passes_url_and_post_body_via_stdin_config_not_cli_args() {
    let (_launches, cmds) = crate::network::probe_dry_run(true, || {
        let _ = run_curl(
            "https://intranet.example.invalid/login",
            Some("userId=alice&userPw=super-secret-pw"),
            None,
        );
    });
    assert_eq!(cmds.len(), 1, "expected 1 recorded curl command");
    let cmd = &cmds[0];
    assert!(
        cmd.args.windows(2).any(|w| w == ["--config", "-"]),
        "curl must read config from stdin (--config -): {:?}",
        cmd.args
    );
    assert!(
        cmd.args.iter().all(|a| !a.contains("super-secret-pw") && !a.contains("intranet.example.invalid")),
        "URL and POST body must not appear in CLI args: {:?}",
        cmd.args
    );
    let stdin_text = String::from_utf8_lossy(&cmd.stdin);
    assert!(stdin_text.contains("url = \"https://intranet.example.invalid/login\""));
    assert!(stdin_text.contains("super-secret-pw"));
}

/// H-08: non-UTF-8 ZIP payload bytes (including trailing 0x0A) are preserved verbatim.
#[test]
fn parse_curl_output_preserves_raw_binary_zip_bytes() {
    let raw_zip = b"PK\x03\x04\xFF\xFE\x80\x81\x00\x0A";
    let mut stdout = raw_zip.to_vec();
    stdout.extend_from_slice(b"\n__KA_HTTP_STATUS__:200");
    let resp = parse_curl_output(&stdout, b"", true).unwrap();
    assert_eq!(resp.status, 200);
    assert!(resp.is_zip());
    assert_eq!(resp.body, raw_zip, "binary bytes must not be altered by UTF-8 lossy decoding");
}

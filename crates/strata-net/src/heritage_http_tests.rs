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

/// P1-2: URLs containing C0/DEL control characters (e.g. malicious form.action with newline
/// directive injection) must fail closed before launching curl.
#[test]
fn p1_2_rejects_url_control_char_injection_in_run_curl_and_search_region() {
    let mut form = HeritageForm {
        action: "/search\noutput = \"pwned\"".to_owned(),
        fields: vec![("sido".to_owned(), String::new())],
        sido_field: "sido".to_owned(),
        sigungu_field: "gugun".to_owned(),
        sido_options: vec![("47".to_owned(), "경북".to_owned())],
        sigungu_options: vec![("47130".to_owned(), "경주시".to_owned())],
        ..HeritageForm::default()
    };
    let mut region_res = Ok((0, String::new()));
    let mut direct_res = Ok(HeritageHttpResponse { status: 200, body: Vec::new() });
    let (launches, cmds) = crate::network::probe_dry_run(true, || {
        region_res = search_region("https://intranet.example.invalid/list", &form, "경북", "경주시", 10, None);
        direct_res = run_curl("https://intranet.example.invalid/x\r\nproxy = http://evil", None, None);
    });
    assert!(region_res.is_err(), "newline in form.action must be rejected");
    assert!(direct_res.is_err(), "CR/LF in direct URL must be rejected");
    assert_eq!(launches, 0, "curl must never launch for injected URLs");
    assert!(cmds.is_empty());

    form.action = "/search\x7Fbad".to_owned();
    let (del_launches, _) = crate::network::probe_dry_run(true, || {
        assert!(search_region("https://intranet.example.invalid/list", &form, "경북", "경주시", 10, None).is_err());
    });
    assert_eq!(del_launches, 0);
}

/// P1-2: POST body rejects NUL bytes and neutralizes leading `@` (curl local file read syntax).
#[test]
fn p1_2_rejects_nul_body_and_neutralizes_leading_at() {
    let mut nul_res = Ok(HeritageHttpResponse { status: 200, body: Vec::new() });
    let (nul_launches, _) = crate::network::probe_dry_run(true, || {
        nul_res = run_curl("https://intranet.example.invalid/login", Some("a=1\0b=2"), None);
    });
    assert!(nul_res.is_err(), "NUL byte in POST body must be rejected");
    assert_eq!(nul_launches, 0);

    let (_launches, cmds) = crate::network::probe_dry_run(true, || {
        let _ = run_curl("https://intranet.example.invalid/login", Some("@/etc/passwd"), None);
    });
    assert_eq!(cmds.len(), 1);
    let stdin_text = String::from_utf8_lossy(&cmds[0].stdin);
    assert!(!stdin_text.contains("data-binary = \"@"), "leading @ must be neutralized: {stdin_text}");
    assert!(stdin_text.contains("data-binary = \"%40/etc/passwd\""), "got: {stdin_text}");
}

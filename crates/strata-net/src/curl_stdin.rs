//! curl 에 주소를 명령줄이 아니라 표준입력의 설정 글(`--config -`, `url = "…"`)로 준다(SEC1).
//! VWorld 키 등 주소에 든 값이 프로세스 명령줄(작업 관리자·다른 프로그램)에 보이지 않게 — 받는 일은 그대로 curl 이 한다.

use std::process::{Command, Output};

/// Rejects ASCII C0/DEL control characters (`\r`, `\n`, `\0`, etc.) so untrusted URLs cannot
/// inject extra directives into `curl --config -` stdin (P1-2 / H-07).
///
/// # Errors
/// Returns `InvalidInput` if `url` contains any C0 control character (`<= 0x1F`) or DEL (`0x7F`).
pub fn validate_curl_url(url: &str) -> std::io::Result<()> {
    if url.chars().any(|c| c <= '\x1F' || c == '\x7F') {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "curl URL contains control characters",
        ));
    }
    Ok(())
}

/// curl 설정 파일 한 줄 `url = "…"` — 따옴표 안의 `\` 와 `"` 는 `\` 로 막고 제어문자는 제거한다.
#[must_use]
pub fn curl_url_config(url: &str) -> String {
    let clean: String = url.chars().filter(|&c| c > '\x1F' && c != '\x7F').collect();
    format!("url = \"{}\"\n", clean.replace('\\', "\\\\").replace('"', "\\\""))
}

/// Fallible `url = "..."\n` builder that fails closed on C0/DEL control characters (P1-2 / H-07).
///
/// # Errors
/// Returns `InvalidInput` if `url` contains control characters.
pub fn try_curl_url_config(url: &str) -> std::io::Result<String> {
    validate_curl_url(url)?;
    Ok(curl_url_config(url))
}

/// Builds a `data = "..."\n` or `data-binary = "..."\n` curl config line, rejecting NUL bytes
/// and neutralizing a leading `@` (curl local file read syntax) for form POST bodies (P1-2 / H-07).
///
/// # Errors
/// Returns `InvalidInput` if `body` contains a NUL (`\0`) byte.
pub fn curl_data_config_line(directive: &str, body: &str) -> std::io::Result<String> {
    if body.contains('\0') {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "curl POST body contains NUL byte",
        ));
    }
    let safe_body = match body.strip_prefix('@') {
        Some(rest) => format!("%40{rest}"),
        None => body.to_owned(),
    };
    let escaped = safe_body
        .replace('\\', "\\\\")
        .replace('"', "\\\"")
        .replace('\r', "\\r")
        .replace('\n', "\\n")
        .replace('\t', "\\t");
    Ok(format!("{directive} = \"{escaped}\"\n"))
}

/// 옵션을 단 curl 명령에 `--config -` 를 붙이고, 표준입력으로 줄 설정 글을 함께 돌려준다.
#[must_use]
pub fn with_url_on_stdin(mut cmd: Command, url: &str) -> (Command, String) {
    cmd.args(["--config", "-"]);
    (cmd, curl_url_config(url))
}

/// 주소를 표준입력으로 넘겨 curl 을 돌리고 끝까지 기다린다(표준출력·오류는 모은다).
///
/// # Errors
/// 주소에 제어문자가 있거나 curl 을 시작하지 못하거나 표준입력에 쓰지 못함.
pub fn output_with_url_on_stdin(cmd: Command, url: &str) -> std::io::Result<Output> {
    validate_curl_url(url)?;
    let (cmd, config) = with_url_on_stdin(cmd, url);
    crate::network::run_curl_url_with_stdin(cmd, url, config.as_bytes())
}

/// As [`output_with_url_on_stdin`]; `give_up` is asked while curl runs, and `Ok(None)` means that curl was
/// ended because it said yes.
///
/// # Errors
/// URL contains control characters, or curl cannot be started or its standard input cannot be written.
pub fn output_with_url_on_stdin_until(cmd: Command, url: &str, give_up: &dyn Fn() -> bool) -> std::io::Result<Option<Output>> {
    validate_curl_url(url)?;
    let (cmd, config) = with_url_on_stdin(cmd, url);
    crate::network::run_curl_url_with_stdin_until(cmd, url, config.as_bytes(), give_up)
}

#[cfg(test)]
#[path = "curl_stdin_tests.rs"]
mod tests;

//! GET for the public map services the reference maps are fetched from (KIGAM geology, later NAAS soil and
//! VWorld rivers and parcels).
//!
//! C++ `ReferenceMapPreparation::download` (`target/cpp-ref/src/core/PreparedReferenceMap.cpp:45-93`): a
//! request is given up when no byte arrives for the idle time, and in any case after the total time; a
//! timeout and any other failure are told apart, because a slow answer is worth asking for in smaller
//! pieces and a refused one is not. The request goes through this crate's one gate (`network.rs`), so the
//! offline switch holds, and the address is handed to curl on its standard input, never on the command line.

use std::process::Command;

#[cfg(test)]
#[path = "reference_http_tests.rs"]
mod tests;

/// Why a request brought no body.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReferenceFailure {
    /// No byte for the idle time, or the total time ran out.
    Timeout,
    /// The remote service returned HTTP 503 (maintenance / temporary outage).
    ServiceUnavailable,
    /// Not reached, refused, an HTTP error status, or the network is switched off.
    Network,
    /// The caller gave the request up while it ran.
    GivenUp,
}

fn command(user_agent: &str, idle_secs: u64, total_secs: u64) -> Command {
    let mut cmd = Command::new(if cfg!(target_os = "windows") { "curl.exe" } else { "curl" });
    // No console window flashes over the app while curl runs.
    strata_types::process::no_window(&mut cmd);
    // --fail: an HTTP error status is a failure without a body (Qt reports it as an error to the C++).
    // --speed-limit 1 --speed-time N: given up when less than a byte a second arrives for N seconds, which
    // is the C++ inactivity limit; --max-time is its absolute limit.
    cmd.args(["-sS", "--fail", "--connect-timeout"]).arg(idle_secs.to_string());
    cmd.args(["--speed-limit", "1", "--speed-time"]).arg(idle_secs.to_string());
    cmd.arg("--max-time").arg(total_secs.to_string());
    // Follow HTTPS/HTTP redirects only while online; offline local curl refuses redirect flags (NET0c3).
    if crate::network::is_allowed() {
        cmd.args(["--location", "--max-redirs", "5", "--proto-redir", "=http,https"]);
    }
    if cfg!(target_os = "windows") {
        // Avoid Windows Schannel failing on unreachable government CRL/OCSP responders while keeping checks when reachable.
        cmd.arg("--ssl-revoke-best-effort");
    }
    cmd.args(["-A", user_agent]);
    cmd
}

/// True when curl `--fail` stderr reports HTTP 503 (`returned error: 503`), anchored against `5030` etc.
fn is_http_503_stderr(stderr: &[u8]) -> bool {
    let text = String::from_utf8_lossy(stderr);
    let needle = "error: 503";
    let mut rest = text.as_ref();
    while let Some(pos) = rest.find(needle) {
        let after = &rest[pos + needle.len()..];
        if after.as_bytes().first().is_none_or(|b| !b.is_ascii_digit()) {
            return true;
        }
        rest = after;
    }
    false
}

/// curl ends with 28 when a time limit ran out ("Operation timeout", also for --speed-time),
/// and 22 with `error: 503` when the service returns HTTP 503 Service Unavailable.
fn failure_of(exit_code: Option<i32>, stderr: &[u8]) -> ReferenceFailure {
    if exit_code == Some(28) {
        ReferenceFailure::Timeout
    } else if exit_code == Some(22) && is_http_503_stderr(stderr) {
        ReferenceFailure::ServiceUnavailable
    } else {
        ReferenceFailure::Network
    }
}

/// Fetches `url` and returns the body of a successful answer. `give_up` is asked while the request runs;
/// when it says yes the request is ended at once (the C++ aborts the transfer when the user cancels,
/// `PreparedReferenceMap.cpp:67-68`, `:81`).
///
/// # Errors
/// See [`ReferenceFailure`].
pub fn reference_get(url: &str, user_agent: &str, idle_secs: u64, total_secs: u64, give_up: &dyn Fn() -> bool) -> Result<Vec<u8>, ReferenceFailure> {
    reference_get_from(url, user_agent, None, idle_secs, total_secs, give_up)
}

/// [`reference_get`] with a `Referer` header, for a service that checks the user's key against the
/// address the key is registered for (VWorld; C++ `RiverMapService.cpp:128`).
///
/// # Errors
/// See [`ReferenceFailure`].
pub fn reference_get_from(url: &str, user_agent: &str, referer: Option<&str>, idle_secs: u64, total_secs: u64, give_up: &dyn Fn() -> bool) -> Result<Vec<u8>, ReferenceFailure> {
    let mut command = command(user_agent, idle_secs, total_secs);
    if let Some(referer) = referer {
        command.args(["-e", referer]);
    }
    let output = crate::curl_stdin::output_with_url_on_stdin_until(command, url, give_up).map_err(|_| ReferenceFailure::Network)?;
    let Some(output) = output else {
        return Err(ReferenceFailure::GivenUp);
    };
    if output.status.success() {
        Ok(output.stdout)
    } else {
        Err(failure_of(output.status.code(), &output.stderr))
    }
}

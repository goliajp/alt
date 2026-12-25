//! Single integration-test binary for alt-web.
mod endpoint_smoke;
// needs root, which the runs on macOS have not
#[cfg(target_os = "linux")]
mod owned;

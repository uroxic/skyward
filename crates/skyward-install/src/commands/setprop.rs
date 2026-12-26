//! setprop as an install script runs it while restart/power-off interception
//! is on: the property that makes init restart or power off the phone is
//! refused, and every other property goes to the stock recovery's setprop.

use super::Io;
use std::ffi::OsString;
use std::os::unix::process::CommandExt;
use std::path::PathBuf;
use std::process::{Command, Stdio};

pub(super) fn run(args: &[OsString], io: &mut Io) -> i32 {
    if std::env::var_os("SKYWARD_BLOCK_REBOOT").is_some() && args.iter().any(|arg| arg == "sys.powerctl") {
        let _ = writeln!(io.errors, "setprop: sys.powerctl is blocked by Skyward during install");
        return 1;
    }
    // The stock setprop is usually a link to the recovery's multi-call
    // binary, so it is started under the name `setprop` to pick that applet.
    let stock = std::env::var_os("SKYWARD_STOCK_SETPROP").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("/system/bin/toolbox"));
    match Command::new(stock).arg0("setprop").args(args).stdin(Stdio::inherit()).stdout(Stdio::inherit()).stderr(Stdio::inherit()).status() {
        Ok(status) => status.code().unwrap_or(1),
        Err(e) => {
            let _ = writeln!(io.errors, "setprop: {e}");
            1
        }
    }
}

// --------------------------------------------------------------------------------------------------------------------
// Border Line entry point. A shell around the library; the logic lives in its modules.

use std::process::ExitCode;

use border_line::cli::{self, Command};
use border_line::prelude::*;

fn main() -> ExitCode {
    let _logger = match flexi_logger::Logger::try_with_env_or_str("info, wgpu_core=warn, wgpu_hal=error, naga=warn")
        .and_then(|l| l.log_to_stderr().format(flexi_logger::colored_default_format).start())
    {
        Ok(handle) => handle,
        Err(e) => {
            // No logger means nowhere else to say it.
            eprintln!("could not start logging: {e}"); // IGNORE_SMELL
            return ExitCode::FAILURE;
        }
    };
    log::info!("{} starting", banner());

    let args: Vec<String> = std::env::args().skip(1).collect();
    let result = cli::parse(&args).and_then(|cmd| match cmd {
        Command::Help => {
            log::info!("\n{}", cli::USAGE);
            Ok(())
        }
        Command::Render { doc, out, scale, size, transparent } => {
            border_line::export::render_file(&doc, &out, size, &border_line::RenderOptions { scale, transparent })
        }
        Command::Edit { doc } => border_line::app::run(doc),
    });
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            log::error!("{e:#}");
            ExitCode::FAILURE
        }
    }
}

//! `library setting`: one saved setting.

use anyhow::Result;
use clap::Args;
use parallax_core::settings;
use parallax_library::Library;

use crate::output::{Output, print_json};

#[derive(Args)]
pub struct SettingArgs {
    key: String,
    value: Option<String>,
    #[arg(long)]
    clear: bool,
}

pub fn run(lib: &Library, args: SettingArgs, output: Output) -> Result<()> {
    let SettingArgs { key, value, clear } = args;
    let setting = settings::find(&key)?;
    let read = !clear && value.is_none();
    if clear {
        lib.set_setting(setting.key, None)?;
    } else if value.is_some() {
        lib.set_setting(setting.key, setting.check(value)?.as_deref())?;
    }
    if output.is_json() {
        let value = setting.visible(lib.setting(setting.key)?);
        return print_json(&serde_json::json!({ "key": setting.key, "value": value }));
    }
    if read {
        let value = setting.visible(lib.setting(setting.key)?);
        println!("{}", value.unwrap_or_default());
    }
    Ok(())
}

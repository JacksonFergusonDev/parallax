//! `library setting`: one saved setting.

use anyhow::Result;
use clap::Args;
use parallax_core::settings;
use parallax_library::Library;

#[derive(Args)]
pub struct SettingArgs {
    key: String,
    value: Option<String>,
    #[arg(long)]
    clear: bool,
}

pub fn run(lib: &Library, args: SettingArgs) -> Result<()> {
    let SettingArgs { key, value, clear } = args;
    let setting = settings::find(&key)?;
    if clear {
        lib.set_setting(setting.key, None)?;
    } else if value.is_some() {
        lib.set_setting(setting.key, setting.check(value)?.as_deref())?;
    } else {
        let value = setting.visible(lib.setting(setting.key)?);
        println!("{}", value.unwrap_or_default());
    }
    Ok(())
}

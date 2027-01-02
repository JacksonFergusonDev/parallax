//! `parallax-cli devices`.

use std::path::Path;

use anyhow::Result;
use parallax_device_kobo::KoboDevice;

use crate::kindle;
use crate::output::{Output, print_json, table};

pub fn run(volumes: Option<&Path>, output: Output) -> Result<()> {
    let kobos = match volumes {
        Some(dir) => KoboDevice::detect(dir),
        None => KoboDevice::detect_mounted(),
    };
    let mut infos: Vec<_> = kobos.iter().map(KoboDevice::info).collect();
    infos.extend(kindle::infos(volumes));
    if output.is_json() {
        return print_json(&infos);
    }
    if infos.is_empty() {
        println!("No devices found.");
    }
    if !infos.is_empty() {
        let mut rows = table(&["Model", "Firmware", "Mount", "Changes"]);
        for i in infos {
            let changes = match &i.read_only {
                None => "allowed".to_owned(),
                Some(why) => format!("read-only: {why}"),
            };
            rows.add_row([i.model, i.firmware, i.mount.to_string(), changes]);
        }
        println!("{rows}");
    }
    Ok(())
}

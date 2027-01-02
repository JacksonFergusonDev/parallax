//! `parallax-cli epub-info`.

use std::path::Path;

use anyhow::Result;

use crate::output::{Output, print_json};

pub fn run(file: &Path, output: Output) -> Result<()> {
    let epub = parallax_epub::Epub::open(file)?;
    let metadata = epub.metadata();
    let cover = epub
        .cover()?
        .map(|c| format!("{} ({} bytes)", c.media_type, c.data.len()));
    if output.is_json() {
        return print_json(&serde_json::json!({ "metadata": metadata, "cover": cover }));
    }
    println!("{metadata:#?}");
    println!("cover: {}", cover.as_deref().unwrap_or("none"));
    Ok(())
}

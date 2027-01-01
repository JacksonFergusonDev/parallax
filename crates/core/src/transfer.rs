//! Sending a batch of books to any device: the progress events, what came of
//! each book, and the loop that reports both.

use serde::Serialize;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "snake_case", tag = "stage")]
pub enum Progress {
    Preparing {
        index: usize,
        total: usize,
        file: String,
    },
    Converting {
        index: usize,
        total: usize,
        file: String,
    },
    ProcessingComic {
        index: usize,
        total: usize,
        file: String,
        page: usize,
        pages: usize,
    },
    Copying {
        index: usize,
        total: usize,
        file: String,
        bytes: u64,
        total_bytes: u64,
    },
    Done {
        index: usize,
        total: usize,
        file: String,
        device_path: String,
    },
    Failed {
        index: usize,
        total: usize,
        file: String,
        error: String,
    },
}

#[derive(Debug, Clone, Serialize)]
pub struct SendOutcome {
    /// What was sent: a file path, or a library book's title.
    pub source: String,
    pub book_id: Option<i64>,
    pub result: Result<SentInfo, String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct SentInfo {
    pub device_path: String,
    pub content_id: String,
    pub bytes: u64,
    /// Comic pages left out because they aren't readable images.
    pub skipped_pages: Vec<String>,
    /// Only the title, author and series were updated; the file on the
    /// device was left as it was (a comic that is there as its original CBZ).
    pub details_only: bool,
}

pub(crate) type Stage<'a> = &'a dyn Fn(usize, usize, String) -> Progress;

pub(crate) fn copy_progress(stage: &mut dyn FnMut(Stage<'_>)) -> impl FnMut(u64, u64) + '_ {
    move |bytes, total_bytes| {
        stage(&|index, total, file| Progress::Copying {
            index,
            total,
            file,
            bytes,
            total_bytes,
        });
    }
}

/// Runs `send` for each label, wrapping it with stage and result events.
pub(crate) fn run_batch(
    labels: &[String],
    mut on_progress: impl FnMut(Progress),
    mut send: impl FnMut(usize, &mut dyn FnMut(Stage<'_>)) -> SendOutcome,
) -> Vec<SendOutcome> {
    let total = labels.len();
    (0..total)
        .map(|i| {
            let (index, file) = (i + 1, labels[i].clone());
            let outcome = send(i, &mut |stage: Stage<'_>| {
                on_progress(stage(index, total, file.clone()));
            });
            on_progress(match &outcome.result {
                Ok(info) => Progress::Done {
                    index,
                    total,
                    file,
                    device_path: info.device_path.clone(),
                },
                Err(error) => Progress::Failed {
                    index,
                    total,
                    file,
                    error: error.clone(),
                },
            });
            outcome
        })
        .collect()
}

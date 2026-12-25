//! What the tests of several modules need: a mix that changes fast enough, and a folder.

use std::fs;
use std::path::PathBuf;

use kelva_bench_load::mix::Mix;
use serde_json::{Value, json};

/// The shipped mix, but each point changes once in `seconds` on average.
pub fn mix_that_changes_every(seconds: u32) -> Mix {
    let mut file: Value = serde_json::from_str(include_str!("../../../mix.json")).unwrap();
    for class in file["classes"].as_array_mut().unwrap() {
        class["change_every_seconds"] = json!(seconds);
    }
    Mix::read(file.to_string().as_bytes()).unwrap()
}

/// So many levels, each of which changes once a minute. They are read every 30 seconds.
pub fn mix_of(points: u32, read_by: &str) -> Mix {
    let class = json!({
        "name": "levels", "points": points, "object": "analog-input", "units": "percent", "low": 0, "high": 9,
        "change": 1, "change_every_seconds": 60, "read_by": read_by, "read_every_seconds": 30,
    });
    let file = json!({ "$schema": "mix.schema.json", "note": "", "classes": [class] });
    Mix::read(file.to_string().as_bytes()).unwrap()
}

/// An empty folder that goes with the test.
pub struct Folder(pub PathBuf);

impl Folder {
    pub fn new(name: &str) -> Self {
        let name = format!("kelva-bench-load-{name}-{}", std::process::id());
        let path = std::env::temp_dir().join(name);
        fs::create_dir(&path).unwrap();
        Self(path)
    }

    pub fn files(&self) -> Vec<String> {
        let all = fs::read_dir(&self.0).unwrap();
        all.map(|file| file.unwrap().file_name().into_string().unwrap())
            .collect()
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

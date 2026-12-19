use super::*;

fn config(dir: &Path) -> Config {
    Config { dir: dir.to_path_buf(), importer: dir.join("no-such-importer"), max_bytes: 1 << 20, server: "http://127.0.0.1:8090".into() }
}

fn temp(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("openecraft-uploads-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    dir
}

#[test]
fn progress_lines_of_the_importer_are_read() {
    assert_eq!(progress("progress 2000 23099"), Some((2000, 23099)));
    assert_eq!(progress("  progress 0 5\r"), Some((0, 5)));
    assert_eq!(progress("unpacking x.edz"), None);
    assert_eq!(progress("progress 1"), None);
    assert_eq!(progress("progress 1 2 3"), None);
}

#[test]
fn only_edz_files_are_taken_by_their_name() {
    assert_eq!(file_name("C:\\fakepath\\Siemens.EDZ").unwrap(), "Siemens.EDZ");
    assert_eq!(file_name("../../a.edz").unwrap(), "a.edz");
    assert!(file_name("parts.csv").is_err());
    assert!(file_name(".edz").is_err());
}

#[test]
fn the_importer_reaches_the_server_on_this_machine() {
    assert_eq!(local_address("0.0.0.0:8095".parse().unwrap()), "http://127.0.0.1:8095");
    assert_eq!(local_address("[::]:8090".parse().unwrap()), "http://[::1]:8090");
    assert_eq!(local_address("192.168.1.5:8090".parse().unwrap()), "http://192.168.1.5:8090");
}

#[test]
fn the_token_goes_in_the_environment_not_on_the_command_line() {
    let libraries = [PathBuf::from("C:/eplan/IEC_symbol.esl"), PathBuf::from("up.master-data/SPECIAL.esl")];
    let c = command(&config(Path::new("up")), Path::new("up/1.edz"), "secret", &libraries);
    let args: Vec<String> = c.get_args().map(|a| a.to_string_lossy().into_owned()).collect();
    assert_eq!(args, ["parts_import", "--path", "up/1.edz", "--master_data", "C:/eplan/IEC_symbol.esl;up.master-data/SPECIAL.esl"]);
    let c = command(&config(Path::new("up")), Path::new("up/1.edz"), "secret", &[]);
    assert_eq!(c.get_args().count(), 3, "no libraries, no master data");
    let env: Vec<(String, String)> = c.get_envs().filter_map(|(k, v)| Some((k.to_string_lossy().into_owned(), v?.to_string_lossy().into_owned()))).collect();
    assert!(env.contains(&("OPENECRAFT_TOKEN".into(), "secret".into())));
    assert!(env.contains(&("OPENECRAFT_SERVER".into(), "http://127.0.0.1:8090".into())));
}

#[test]
fn the_answer_of_the_importer_is_its_json_or_its_last_error() {
    assert_eq!(answer(true, "{\"imported\": 3}\n", "").unwrap()["imported"], 3);
    assert_eq!(answer(false, "", "Error: not a readable EDZ archive").unwrap_err(), "Error: not a readable EDZ archive");
    assert!(answer(true, "nothing", "").is_err());
}

#[test]
fn an_upload_whose_import_cannot_start_fails_and_its_file_is_removed() {
    let dir = temp("fail");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("left-over.edz"), b"7z").unwrap();
    let uploads = Uploads::new(config(&dir), crate::master_data::Libraries::new(None, &dir.join("parts-db.sqlite")).unwrap()).unwrap();
    assert!(!dir.join("left-over.edz").exists(), "files of an earlier run are removed");
    let (job, path) = uploads.begin("Pilz.edz", "admin");
    assert_eq!((job.id, job.state), (1, JobState::Uploading));
    std::fs::write(&path, b"7z").unwrap();
    uploads.received(job.id, 2);
    uploads.queue(job.id, path.clone(), "secret".into());
    let started = std::time::Instant::now();
    while uploads.job(job.id).unwrap().state != JobState::Failed {
        assert!(started.elapsed().as_secs() < 30, "the job ends");
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    let job = uploads.job(job.id).unwrap();
    assert!(job.error.contains("cannot start the importer"), "{}", job.error);
    assert_eq!(job.bytes, 2);
    assert!(!path.exists());
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn an_upload_that_ends_before_it_is_queued_is_removed_and_failed() {
    let dir = temp("broken");
    let uploads = Uploads::new(config(&dir), crate::master_data::Libraries::new(None, &dir.join("parts-db.sqlite")).unwrap()).unwrap();
    // The client went away: the request and its file are dropped.
    let (job, path) = uploads.begin("a.edz", "admin");
    std::fs::write(&path, b"7z").unwrap();
    drop(Arriving::new(uploads.clone(), job.id, path.clone()));
    assert!(!path.exists());
    assert_eq!(uploads.job(job.id).unwrap().state, JobState::Failed);
    // One that arrived whole stays for its import.
    let (job, path) = uploads.begin("b.edz", "admin");
    std::fs::write(&path, b"7z").unwrap();
    Arriving::new(uploads.clone(), job.id, path.clone()).keep();
    assert!(path.exists());
    assert_eq!(uploads.job(job.id).unwrap().state, JobState::Uploading);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn the_newest_jobs_are_kept() {
    let dir = temp("kept");
    let uploads = Uploads::new(config(&dir), crate::master_data::Libraries::new(None, &dir.join("parts-db.sqlite")).unwrap()).unwrap();
    for i in 0..KEPT_JOBS + 5 {
        let (job, _) = uploads.begin(&format!("{i}.edz"), "admin");
        uploads.failed(job.id, "x");
    }
    let list = uploads.list();
    assert_eq!(list.len(), KEPT_JOBS);
    assert_eq!(list[0].name, format!("{}.edz", KEPT_JOBS + 4));
    std::fs::remove_dir_all(dir).unwrap();
}

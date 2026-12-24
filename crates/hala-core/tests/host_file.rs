//! In its own test program because it changes the environment of the whole process.

use std::env;
use std::path::Path;
use std::process::Stdio;

use hala_core::engine;

#[test]
fn host_file_is_removed_from_the_child_only() {
    // SAFETY: this program has a single test, so no other thread reads the environment.
    unsafe { env::set_var("HOST_FILE", "parent-value") };
    let shell = env::var("ComSpec").unwrap();
    let args = ["/d", "/c", "echo [%HOST_FILE%] [%ComSpec%]"].map(str::to_owned);
    // cmd.exe has quoting rules of its own, so pass this one line unquoted.
    let mut command = engine::command(Path::new(&shell), &[]);
    std::os::windows::process::CommandExt::raw_arg(&mut command, args.join(" "));
    let output = command.stdout(Stdio::piped()).output().unwrap();
    let text = String::from_utf8_lossy(&output.stdout);
    assert_eq!(text.trim(), format!("[%HOST_FILE%] [{shell}]"), "only HOST_FILE is missing in the child");
    assert_eq!(env::var("HOST_FILE").as_deref(), Ok("parent-value"));
}

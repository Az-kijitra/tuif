use super::*;
use std::process::Command;

#[test]
fn python_resolution_prefers_active_python_and_falls_back_to_python3_launcher() {
    let python = PathBuf::from(r"C:\venv\Scripts\python.exe");
    let launcher = PathBuf::from(r"C:\Python Launcher\py.exe");
    let (exe, args) = resolve_python_command_with(|name| match name {
        "python.exe" => Some(python.clone()),
        "py.exe" => Some(launcher.clone()),
        _ => None,
    })
    .unwrap();
    assert_eq!(exe, python);
    assert!(args.is_empty());

    let (exe, args) =
        resolve_python_command_with(|name| (name == "py.exe").then(|| launcher.clone())).unwrap();
    assert_eq!(exe, launcher);
    assert_eq!(args, ["-3"]);
    assert!(resolve_python_command_with(|_| None)
        .unwrap_err()
        .contains("Python was not found"));
}

#[test]
fn python_commands_reject_relative_paths_before_resolving_an_interpreter() {
    assert!(build_script_user_command(Path::new("setup.py"))
        .unwrap_err()
        .contains("absolute"));
    assert!(build_elevated_script_params(Path::new("setup.py"))
        .unwrap_err()
        .contains("absolute"));
}

#[cfg(windows)]
#[test]
fn python_user_and_admin_wrapper_execute_literal_paths_and_preserve_exit_code() {
    use std::os::windows::process::CommandExt;

    let Ok((probe_exe, probe_args)) = resolve_python_command_with(resolve_executable) else {
        eprintln!("Python is not installed; real interpreter test skipped");
        return;
    };
    if !Command::new(&probe_exe)
        .args(&probe_args)
        .arg("--version")
        .output()
        .is_ok_and(|o| o.status.success())
    {
        eprintln!("Python executable is a non-functional stub; real interpreter test skipped");
        return;
    }
    let root = tempfile::tempdir().unwrap();
    let special_dir = root.path().join("Tom's 日本語 & [scripts] $name `tick");
    std::fs::create_dir(&special_dir).unwrap();
    let script = special_dir.join("run & $name `tick.PY");
    std::fs::write(
        &script,
        "from pathlib import Path\nimport sys\nPath('result.txt').write_text(str(Path.cwd()) + '\\n' + str(Path(__file__)), encoding='utf-8')\nsys.exit(7)\n",
    )
    .unwrap();
    let expected_paths = [
        std::fs::canonicalize(&special_dir).unwrap(),
        std::fs::canonicalize(&script).unwrap(),
    ];
    let (python, args, cwd) = build_script_user_command(&script).unwrap();
    assert_eq!(cwd, special_dir);
    let result = Command::new(&python)
        .args(&args)
        .current_dir(&cwd)
        .output()
        .unwrap();
    assert_eq!(result.status.code(), Some(7), "{result:?}");
    let marker = std::fs::read_to_string(special_dir.join("result.txt")).unwrap();
    let paths: Vec<_> = marker
        .lines()
        .map(|line| std::fs::canonicalize(line).unwrap())
        .collect();
    assert_eq!(paths, expected_paths);
    std::fs::remove_file(special_dir.join("result.txt")).unwrap();

    let (shell, params, cwd) = build_elevated_script_params(&script).unwrap();
    assert_eq!(cwd, special_dir);
    assert!(params.contains("Read-Host 'Press Enter to close'"));
    assert!(params.contains(&format!(
        "& '{}'",
        escape_ps_single_quoted(&python.to_string_lossy())
    )));
    // Execute the exact wrapper without elevation. Replace only the interactive
    // pause so this test cannot block on a terminal or trigger a UAC prompt.
    let unattended = params.replace(
        "Read-Host 'Press Enter to close' | Out-Null",
        "Write-Output 'PAUSE_REACHED'",
    );
    let result = Command::new(shell)
        .raw_arg(unattended)
        .current_dir(root.path())
        .output()
        .unwrap();
    assert_eq!(result.status.code(), Some(7), "{result:?}");
    let stdout = String::from_utf8_lossy(&result.stdout);
    assert!(stdout.contains("Process exited with code 7"));
    assert!(stdout.contains("PAUSE_REACHED"));
    let marker = std::fs::read_to_string(special_dir.join("result.txt")).unwrap();
    let paths: Vec<_> = marker
        .lines()
        .map(|line| std::fs::canonicalize(line).unwrap())
        .collect();
    assert_eq!(paths, expected_paths);
}

#[test]
fn detect_script_kind_matches_ps1_bat_and_cmd_case_insensitively() {
    assert_eq!(
        detect_script_kind(Path::new("deploy.ps1")),
        Some(ScriptKind::PowerShell)
    );
    assert_eq!(
        detect_script_kind(Path::new("INSTALL.PS1")),
        Some(ScriptKind::PowerShell)
    );
    assert_eq!(
        detect_script_kind(Path::new("build.bat")),
        Some(ScriptKind::Batch)
    );
    assert_eq!(
        detect_script_kind(Path::new("RUN.CMD")),
        Some(ScriptKind::Batch)
    );
    assert_eq!(detect_script_kind(Path::new("notes.txt")), None);
    assert_eq!(detect_script_kind(Path::new("app.exe")), None);
    assert_eq!(detect_script_kind(Path::new("Makefile")), None);
}

#[test]
fn build_script_user_command_formats_powershell_and_batch() {
    let ps_path = Path::new(r"C:\work\my scripts\install.ps1");
    let (exe, args, cwd) = build_script_user_command(ps_path).unwrap();
    let exe_name = exe.file_name().unwrap().to_string_lossy().to_lowercase();
    assert!(exe_name == "pwsh.exe" || exe_name == "powershell.exe");
    assert_eq!(
        args,
        vec![
            "-NoProfile",
            "-ExecutionPolicy",
            "Bypass",
            "-File",
            r"C:\work\my scripts\install.ps1"
        ]
    );
    assert_eq!(cwd, PathBuf::from(r"C:\work\my scripts"));

    let bat_path = Path::new(r"C:\work\a & b\run.bat");
    let (exe, args, cwd) = build_script_user_command(bat_path).unwrap();
    assert!(exe
        .file_name()
        .unwrap()
        .to_string_lossy()
        .eq_ignore_ascii_case("cmd.exe"));
    assert_eq!(args, vec!["/C", "call", r"C:\work\a & b\run.bat"]);
    assert_eq!(cwd, PathBuf::from(r"C:\work\a & b"));

    assert!(build_script_user_command(Path::new("readme.md")).is_err());
}

#[test]
fn build_elevated_script_params_escapes_quotes_and_sets_working_dir() {
    let ps_path = Path::new(r"C:\work\Tom's Scripts\setup.ps1");
    let (exe, params, cwd) = build_elevated_script_params(ps_path).unwrap();
    let exe_name = exe.file_name().unwrap().to_string_lossy().to_lowercase();
    assert!(exe_name == "pwsh.exe" || exe_name == "powershell.exe");
    assert!(params.contains("-ExecutionPolicy Bypass"));
    assert!(params.contains("Set-Location -LiteralPath 'C:\\work\\Tom''s Scripts'"));
    assert!(params.contains("& 'C:\\work\\Tom''s Scripts\\setup.ps1'"));
    assert!(params.contains("Read-Host 'Press Enter to close'"));
    assert_eq!(cwd, PathBuf::from(r"C:\work\Tom's Scripts"));

    let bat_path = Path::new(r"C:\work\my dir\run.cmd");
    let (exe, params, cwd) = build_elevated_script_params(bat_path).unwrap();
    assert!(exe
        .file_name()
        .unwrap()
        .to_string_lossy()
        .eq_ignore_ascii_case("cmd.exe"));
    assert_eq!(
        params,
        r#"/C "cd /d "C:\work\my dir" & call "C:\work\my dir\run.cmd" & echo. & pause""#
    );
    assert_eq!(cwd, PathBuf::from(r"C:\work\my dir"));
}

#[cfg(windows)]
#[test]
fn user_script_commands_execute_real_ps1_and_bat_in_special_path() {
    let tmp = tempfile::tempdir().unwrap();
    let special_dir = tmp.path().join("dir with spaces & 日本語");
    std::fs::create_dir_all(&special_dir).unwrap();

    // 1. PowerShell script
    let ps_script = special_dir.join("hello.ps1");
    let ps_marker = special_dir.join("ps_ok.txt");
    std::fs::write(
        &ps_script,
        "Set-Content -Path 'ps_ok.txt' -Value 'PS_RAN'\n",
    )
    .unwrap();
    let (exe, args, cwd) = build_script_user_command(&ps_script).unwrap();
    let status = Command::new(&exe)
        .args(&args)
        .current_dir(&cwd)
        .status()
        .unwrap();
    assert!(status.success(), "ps1 execution failed");
    assert_eq!(
        std::fs::read_to_string(&ps_marker).unwrap().trim(),
        "PS_RAN"
    );

    // 2. Batch script
    let bat_script = special_dir.join("hello.bat");
    let bat_marker = special_dir.join("bat_ok.txt");
    std::fs::write(&bat_script, "@echo off\r\necho BAT_RAN> bat_ok.txt\r\n").unwrap();
    let (exe, args, cwd) = build_script_user_command(&bat_script).unwrap();
    let status = Command::new(&exe)
        .args(&args)
        .current_dir(&cwd)
        .status()
        .unwrap();
    assert!(status.success(), "bat execution failed");
    assert_eq!(
        std::fs::read_to_string(&bat_marker).unwrap().trim(),
        "BAT_RAN"
    );
}

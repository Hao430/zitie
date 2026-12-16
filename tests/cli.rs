//! CLI 端到端测试：通过 `CARGO_BIN_EXE_zitie` 调用真实二进制。
//! 测试字体取自系统；找不到字体时相关用例跳过。

mod common;

use std::process::Command;

use zitie::config::Config;

fn font_and_text() -> Option<(String, String)> {
    if let Some(p) = common::system_cjk_font_with("静夜思床前明月光") {
        return Some((
            p.to_string_lossy().to_string(),
            "静夜思床前明月光".to_string(),
        ));
    }
    if let Some(p) = common::system_font() {
        return Some((p.to_string_lossy().to_string(), "ABCDEFGH".to_string()));
    }
    eprintln!("跳过：系统未找到可用字体");
    None
}

fn write_cfg(cfg: &Config, prefix: &str) -> std::path::PathBuf {
    let path = common::temp_path(prefix, "toml");
    std::fs::write(&path, toml::to_string_pretty(cfg).unwrap()).unwrap();
    path
}

fn run(args: &[&str]) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_zitie"))
        .args(args)
        .output()
        .expect("无法执行 zitie")
}

#[test]
fn generates_pdf_and_honors_output_override() {
    let Some((font, text)) = font_and_text() else {
        return;
    };
    let default_out = common::temp_path("cli-default", "pdf");
    let override_out = common::temp_path("cli-override", "pdf");

    let mut cfg = Config::default();
    cfg.font.path = font;
    cfg.content.text = text;
    cfg.output.file = default_out.to_string_lossy().to_string();
    cfg.output.title = "静夜思".to_string();
    let cfg_path = write_cfg(&cfg, "cli-cfg");

    let out = run(&[cfg_path.to_str().unwrap()]);
    assert!(
        out.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(stdout.contains("已生成"), "{stdout}");
    assert!(stdout.contains("共 "), "{stdout}");
    let bytes = std::fs::read(&default_out).unwrap();
    assert!(bytes.starts_with(b"%PDF-"));
    let _ = std::fs::remove_file(&default_out);

    let out = run(&[
        cfg_path.to_str().unwrap(),
        "--output",
        override_out.to_str().unwrap(),
    ]);
    let _ = std::fs::remove_file(&cfg_path);
    assert!(
        out.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(override_out.exists());
    assert!(!default_out.exists());
    let _ = std::fs::remove_file(&override_out);
}

#[test]
fn reports_errors_with_nonzero_exit() {
    // 配置文件不存在
    let out = run(&["/no/such/zitie-config.toml"]);
    assert!(!out.status.success());
    assert!(String::from_utf8_lossy(&out.stderr).contains("读取配置失败"));

    // TOML 解析失败
    let bad = common::temp_path("cli-bad", "toml");
    std::fs::write(&bad, "font = [").unwrap();
    let out = run(&[bad.to_str().unwrap()]);
    let _ = std::fs::remove_file(&bad);
    assert!(!out.status.success());
    assert!(String::from_utf8_lossy(&out.stderr).contains("解析 TOML 配置失败"));

    // 配置缺少字体路径
    let empty = common::temp_path("cli-empty", "toml");
    std::fs::write(&empty, "[content]\ntext = \"床\"\n").unwrap();
    let out = run(&[empty.to_str().unwrap()]);
    let _ = std::fs::remove_file(&empty);
    assert!(!out.status.success());
    assert!(String::from_utf8_lossy(&out.stderr).contains("font.path"));

    // 页面放不下格子（--dump-geometry 不依赖字体）
    let mut cfg = Config::default();
    cfg.font.path = "/nonexistent/font.ttf".to_string();
    cfg.content.text = "床".to_string();
    cfg.page.margin_mm = 100.0;
    let path = write_cfg(&cfg, "cli-tiny-page");
    let out = run(&["--dump-geometry", path.to_str().unwrap()]);
    let _ = std::fs::remove_file(&path);
    assert!(!out.status.success());
    assert!(String::from_utf8_lossy(&out.stderr).contains("页面放不下格子"));
}

#[test]
fn help_and_version_exit_successfully() {
    let out = run(&["--help"]);
    assert!(out.status.success());
    assert!(String::from_utf8_lossy(&out.stdout).contains("--dump-geometry"));

    let out = run(&["--version"]);
    assert!(out.status.success());
    assert!(String::from_utf8_lossy(&out.stdout).contains("zitie"));
}

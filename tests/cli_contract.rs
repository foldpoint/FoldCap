use std::io::Write;
use std::process::{Command, Stdio};

use serde_json::Value;

fn foldcap_bin() -> &'static str {
    env!("CARGO_BIN_EXE_foldcap")
}

#[test]
fn cli_invalid_arg_exits_2_with_json_error_distinct_from_cancel() {
    let out = Command::new(foldcap_bin())
        .args(["gui", "--json", "--quality", "abc"])
        .output()
        .expect("run foldcap");
    assert_eq!(out.status.code(), Some(2));
    let body: Value =
        serde_json::from_slice(&out.stdout).expect("stdout must contain valid JSON error");
    assert_eq!(body["schema_version"], 1);
    assert_eq!(body["status"], "error");
    assert_eq!(body["error_code"], "invalid_argument");
}

#[test]
fn cli_invalid_format_rejected_with_exit_2() {
    let out = Command::new(foldcap_bin())
        .args(["capture", "--json", "--format", "bmp"])
        .output()
        .expect("run foldcap");
    assert_eq!(out.status.code(), Some(2));
    let body: Value = serde_json::from_slice(&out.stdout).expect("valid JSON error");
    assert_eq!(body["error_code"], "invalid_argument");
}

#[test]
fn cli_pin_accepts_negative_secondary_monitor_coordinates() {
    let out = Command::new(foldcap_bin())
        .args([
            "pin",
            "--file",
            "/nonexistent/foldcap-test.png",
            "--x",
            "-1200",
            "--y",
            "-400",
        ])
        .output()
        .expect("run foldcap pin");
    // 应进入文件加载错误（exit 1），绝不能被 clap 当作非法短参数（exit 2）拒绝
    assert_eq!(
        out.status.code(),
        Some(1),
        "stderr={}",
        String::from_utf8_lossy(&out.stderr)
    );
}

#[test]
fn cli_info_exposes_schema_version_and_exit_codes() {
    let out = Command::new(foldcap_bin())
        .arg("info")
        .output()
        .expect("run foldcap info");
    assert_eq!(out.status.code(), Some(0));
    let body: Value = serde_json::from_slice(&out.stdout).expect("valid JSON");
    assert_eq!(body["schema_version"], 1);
    assert_eq!(body["binary"], "foldcap");
    assert_eq!(body["exit_codes"]["cancelled"], 10);
    assert_eq!(body["exit_codes"]["permission_denied"], 11);
    assert_eq!(body["exit_codes"]["invalid_args"], 2);
}

#[test]
fn mcp_stdio_enforces_strict_jsonrpc_batch_and_write_restrictions() {
    let mut child = Command::new(foldcap_bin())
        .arg("mcp")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn foldcap mcp");

    {
        let stdin = child.stdin.as_mut().unwrap();
        writeln!(
            stdin,
            r#"{{"jsonrpc":"2.0","id":1,"method":"initialize","params":{{"protocolVersion":"1900-01-01"}}}}"#
        )
        .unwrap();
        writeln!(stdin, r#"[{{"jsonrpc":"2.0","id":2,"method":"ping"}}]"#).unwrap();
        writeln!(stdin, r#"{{"jsonrpc":"2.0","id":null,"method":"ping"}}"#).unwrap();
        writeln!(
            stdin,
            r#"{{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{{"name":"capture_screen","arguments":{{"monitor_index":-1}}}}}}"#
        )
        .unwrap();
        writeln!(
            stdin,
            r#"{{"jsonrpc":"2.0","id":4,"method":"tools/call","params":{{"name":"capture_interactive","arguments":{{"save_path":"forbidden.png"}}}}}}"#
        )
        .unwrap();
        // 超 2 MiB 含中文多字节 UTF-8 的超长行，随后跟一条正常 ping，必须既不崩也不执行尾部
        let big = "中".repeat(750_000); // ~2.25 MiB
        writeln!(stdin, "{big}").unwrap();
        writeln!(stdin, r#"{{"jsonrpc":"2.0","id":5,"method":"ping"}}"#).unwrap();
    }

    let output = child.wait_with_output().expect("wait foldcap mcp");
    assert!(
        output.status.success(),
        "stderr={}",
        String::from_utf8_lossy(&output.stderr)
    );
    let lines: Vec<Value> = String::from_utf8_lossy(&output.stdout)
        .lines()
        .map(|l| serde_json::from_str(l).expect("valid JSON-RPC line"))
        .collect();
    assert_eq!(lines.len(), 7);
    assert_eq!(lines[0]["result"]["protocolVersion"], "2025-03-26");
    assert_eq!(lines[1][0]["id"], 2);
    assert_eq!(lines[2]["error"]["code"], -32600);
    assert_eq!(lines[3]["error"]["code"], -32602);
    assert_eq!(lines[4]["result"]["isError"], true);
    assert_eq!(lines[5]["error"]["code"], -32600);
    assert_eq!(lines[6]["id"], 5);
}

#[test]
fn mcp_interactive_only_hides_and_blocks_window_enumeration() {
    let mut child = Command::new(foldcap_bin())
        .args(["mcp", "--interactive-only"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn foldcap mcp --interactive-only");

    {
        let stdin = child.stdin.as_mut().unwrap();
        writeln!(stdin, r#"{{"jsonrpc":"2.0","id":1,"method":"tools/list"}}"#).unwrap();
        writeln!(
            stdin,
            r#"{{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{{"name":"list_windows","arguments":{{}}}}}}"#
        )
        .unwrap();
    }

    let output = child.wait_with_output().expect("wait foldcap mcp");
    assert!(output.status.success());
    let lines: Vec<Value> = String::from_utf8_lossy(&output.stdout)
        .lines()
        .map(|l| serde_json::from_str(l).expect("valid JSON-RPC line"))
        .collect();
    assert_eq!(lines.len(), 2);
    let names: Vec<&str> = lines[0]["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|t| t["name"].as_str())
        .collect();
    assert_eq!(names, vec!["capture_interactive"]);
    assert_eq!(lines[1]["result"]["isError"], true);
}

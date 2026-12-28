//! On-demand local llama.cpp integration (strictly 127.0.0.1 only).
//! No model files are bundled or copied; nothing is spawned unless requested.

use super::model::{AiAnalysis, AiConfig, AiModelInfo, AiStatus, ProjectAssessment, ProjectInfo};
use super::paths::{ensure_cache_dir, load_config};
use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::Mutex;
use std::thread;
use std::time::{Duration, Instant};

#[cfg(not(feature = "gui"))]
use std::collections::HashMap;
#[cfg(not(feature = "gui"))]
use super::paths::scan_cache_path;
#[cfg(not(feature = "gui"))]
use super::rules::{assess_all, load_rules};

const LLAMA_HOST: &str = "127.0.0.1";
const ALIAS: &str = "pulseboard";
const STARTUP_TIMEOUT: Duration = Duration::from_secs(30);
const POLL_INTERVAL: Duration = Duration::from_millis(200);
const CHAT_TIMEOUT: Duration = Duration::from_secs(60);
const HEALTH_TIMEOUT: Duration = Duration::from_millis(800);
const MAX_MODELS: usize = 60;
const MAX_SCAN_DEPTH: usize = 2;

struct ManagedServer {
    child: Child,
    port: u16,
}

static MANAGED: Mutex<Option<ManagedServer>> = Mutex::new(None);

fn lock_managed() -> std::sync::MutexGuard<'static, Option<ManagedServer>> {
    MANAGED.lock().unwrap_or_else(|e| e.into_inner())
}

fn managed_on_port(port: u16) -> bool {
    lock_managed()
        .as_ref()
        .is_some_and(|state| state.port == port)
}

fn kill_managed(state: Option<ManagedServer>) {
    if let Some(mut managed) = state {
        let _ = managed.child.kill();
        let _ = managed.child.wait();
    }
}

fn env_nonempty(key: &str) -> Option<String> {
    std::env::var(key)
        .ok()
        .map(|value| value.trim().trim_matches('"').to_string())
        .filter(|value| !value.is_empty())
}

fn port_open(port: u16) -> bool {
    let Ok(addr) = format!("{}:{}", LLAMA_HOST, port).parse::<SocketAddr>() else {
        return false;
    };
    TcpStream::connect_timeout(&addr, Duration::from_millis(300)).is_ok()
}

/// Discover `llama-server.exe`: env > config > app exe dir > PATH > WindowsApps.
fn find_llama_exe(config: &AiConfig) -> Option<PathBuf> {
    let mut candidates: Vec<PathBuf> = Vec::new();
    if let Some(value) = env_nonempty("PULSEBOARD_LLAMA_EXE")
        .or_else(|| env_nonempty("PULSEBOARD_LLAMA_BIN"))
    {
        candidates.push(PathBuf::from(value));
    }
    if let Some(value) = config
        .llama_exe
        .as_deref()
        .map(str::trim)
        .filter(|v| !v.is_empty())
    {
        candidates.push(PathBuf::from(value));
    }
    if let Ok(exe) = std::env::current_exe() {
        let dir = exe.parent().unwrap_or(Path::new("."));
        for name in ["llama-server.exe", "llama-server", "llama.exe", "llama"] {
            candidates.push(dir.join(name));
        }
    }
    if let Some(path_var) = std::env::var_os("PATH") {
        for dir in std::env::split_paths(&path_var) {
            let dir = PathBuf::from(dir.to_string_lossy().trim_matches('"'));
            for name in ["llama-server.exe", "llama-server", "llama.exe", "llama"] {
                candidates.push(dir.join(name));
            }
        }
    }
    #[cfg(windows)]
    if let Some(local) = env_nonempty("LOCALAPPDATA") {
        let apps = PathBuf::from(local).join(r"Microsoft\WindowsApps");
        candidates.push(apps.join("llama-server.exe"));
        candidates.push(apps.join("llama.exe"));
    }

    // Also allow a configured directory containing llama-server.exe.
    let expanded: Vec<PathBuf> = candidates
        .into_iter()
        .flat_map(|candidate| {
            if candidate.is_dir() {
                vec![
                    candidate.join("llama-server.exe"),
                    candidate.join("llama-server"),
                    candidate.join("llama.exe"),
                ]
            } else {
                vec![candidate]
            }
        })
        .collect();
    expanded.into_iter().find(|path| path.is_file())
}

/// Recursively collect up to `MAX_SCAN_DEPTH` levels of `.gguf` files, sorted by path.
fn scan_gguf(models_dir: &Path) -> Vec<AiModelInfo> {
    let mut found: Vec<(PathBuf, u64)> = Vec::new();
    let mut stack = vec![(models_dir.to_path_buf(), 0usize)];
    while let Some((dir, depth)) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        let mut children: Vec<PathBuf> = entries.flatten().map(|e| e.path()).collect();
        children.sort();
        for path in children {
            if path.is_dir() {
                if depth < MAX_SCAN_DEPTH {
                    stack.push((path, depth + 1));
                }
                continue;
            }
            let name = path
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or_default()
                .to_ascii_lowercase();
            if !name.ends_with(".gguf") {
                continue;
            }
            let size_bytes = std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
            found.push((path, size_bytes));
        }
    }
    found.sort_by(|a, b| a.0.cmp(&b.0));
    found
        .into_iter()
        .take(MAX_MODELS)
        .map(|(path, size_bytes)| {
            let name = path
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or_default()
                .to_string();
            AiModelInfo {
                is_mmproj: name.to_ascii_lowercase().contains("mmproj"),
                name,
                path: path.to_string_lossy().into_owned(),
                size_bytes,
            }
        })
        .collect()
}

fn is_embedding_or_reranker(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    lower.starts_with("bge-")
        || lower.contains("embedding")
        || lower.contains("embed")
        || lower.contains("rerank")
}

fn is_chat_model(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    lower.contains("instruct")
        || lower.contains("-it")
        || lower.contains("_it")
        || lower.contains("chat")
        || lower.contains("gemma")
        || lower.contains("inkling")
}

/// Returns the resolved absolute model path and its short display name.
fn resolve_model(config: &AiConfig, models: &[AiModelInfo]) -> Option<(PathBuf, String)> {
    let models_dir = PathBuf::from(&config.models_dir);
    if let Some(requested) = config.model.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        let direct = PathBuf::from(requested);
        if direct.is_absolute() && direct.is_file() {
            let name = direct
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or(requested)
                .to_string();
            return Some((direct, name));
        }
        let relative = models_dir.join(requested);
        if relative.is_file() {
            let name = relative
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or(requested)
                .to_string();
            return Some((relative, name));
        }
        let needle = requested.replace('\\', "/").to_ascii_lowercase();
        return models
            .iter()
            .filter(|m| !m.is_mmproj) // never auto-resolve a projection file by name
            .find(|m| {
                let path = m.path.replace('\\', "/").to_ascii_lowercase();
                path == needle
                    || path.ends_with(&format!("/{}", needle))
                    || m.name.to_ascii_lowercase() == needle
            })
            .map(|m| (PathBuf::from(&m.path), m.name.clone()));
    }

    // Prefer chat/instruct models, then other non-mmproj models, then embeddings as last resort.
    let mut best: Option<(u8, &AiModelInfo)> = None;
    for model in models.iter().filter(|m| !m.is_mmproj) {
        let rank = if is_embedding_or_reranker(&model.name) {
            2
        } else if is_chat_model(&model.name) {
            0
        } else {
            1
        };
        if best.is_none_or(|(best_rank, _)| rank < best_rank) {
            best = Some((rank, model));
        }
    }
    best.map(|(_, m)| (PathBuf::from(&m.path), m.name.clone()))
}

fn spawn_hidden(program: &Path, args: &[String], log_path: &Path) -> std::io::Result<Child> {
    if let Some(parent) = log_path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let log = std::fs::File::create(log_path)?;
    let err = log.try_clone()?;
    let mut command = Command::new(program);
    command
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::from(log))
        .stderr(Stdio::from(err));
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    command.spawn()
}

/// Minimal HTTP/1.1 client over loopback TCP; no external crates required.
fn http_request(
    port: u16,
    method: &str,
    path: &str,
    extra_headers: &[(&str, &str)],
    body: Option<&[u8]>,
    timeout: Duration,
) -> Result<(u16, String), String> {
    let addr: SocketAddr = format!("{}:{}", LLAMA_HOST, port)
        .parse()
        .map_err(|_| format!("无效的本地端口: {}", port))?;
    let mut stream = TcpStream::connect_timeout(&addr, timeout)
        .map_err(|e| format!("无法连接本地模型服务 {}:{}: {}", LLAMA_HOST, port, e))?;
    let _ = stream.set_read_timeout(Some(timeout));
    let _ = stream.set_write_timeout(Some(timeout));

    let mut request = format!(
        "{} {} HTTP/1.1\r\nHost: {}:{}\r\nConnection: close\r\n",
        method, path, LLAMA_HOST, port
    );
    for (key, value) in extra_headers {
        request.push_str(key);
        request.push_str(": ");
        request.push_str(value);
        request.push_str("\r\n");
    }
    if let Some(payload) = body {
        request.push_str(&format!("Content-Length: {}\r\n", payload.len()));
    }
    request.push_str("\r\n");
    stream
        .write_all(request.as_bytes())
        .map_err(|e| format!("发送本地模型请求失败: {}", e))?;
    if let Some(payload) = body {
        stream
            .write_all(payload)
            .map_err(|e| format!("发送本地模型请求体失败: {}", e))?;
    }
    stream
        .flush()
        .map_err(|e| format!("刷新本地模型请求失败: {}", e))?;

    let mut reader = BufReader::new(&mut stream);
    let mut status_line = String::new();
    reader
        .read_line(&mut status_line)
        .map_err(|e| format!("读取本地模型响应失败: {}", e))?;
    let status = status_line
        .split_whitespace()
        .nth(1)
        .and_then(|code| code.parse::<u16>().ok())
        .ok_or_else(|| format!("本地模型返回了无效的 HTTP 响应: {}", status_line.trim()))?;

    let mut content_length: Option<usize> = None;
    let mut chunked = false;
    loop {
        let mut line = String::new();
        if reader
            .read_line(&mut line)
            .map_err(|e| format!("读取本地模型响应头失败: {}", e))?
            == 0
        {
            break;
        }
        let line = line.trim();
        if line.is_empty() {
            break;
        }
        if let Some((key, value)) = line.split_once(':') {
            if key.eq_ignore_ascii_case("content-length") {
                content_length = value.trim().parse().ok();
            } else if key.eq_ignore_ascii_case("transfer-encoding")
                && value.to_ascii_lowercase().contains("chunked")
            {
                chunked = true;
            }
        }
    }

    let mut bytes = Vec::new();
    if chunked {
        loop {
            let mut line = String::new();
            reader
                .read_line(&mut line)
                .map_err(|e| format!("读取分块响应长度失败: {}", e))?;
            let size_text = line.trim().split(';').next().unwrap_or("");
            let size = usize::from_str_radix(size_text, 16)
                .map_err(|_| "本地模型返回了无效的分块响应长度".to_string())?;
            if size == 0 {
                break;
            }
            let mut chunk = vec![0u8; size];
            reader
                .read_exact(&mut chunk)
                .map_err(|e| format!("读取分块响应内容失败: {}", e))?;
            bytes.extend_from_slice(&chunk);
            let mut crlf = [0u8; 2];
            reader
                .read_exact(&mut crlf)
                .map_err(|e| format!("读取分块响应分隔符失败: {}", e))?;
        }
    } else if let Some(len) = content_length {
        bytes.resize(len, 0);
        reader
            .read_exact(&mut bytes)
            .map_err(|e| format!("读取本地模型响应体失败: {}", e))?;
    } else {
        reader
            .read_to_end(&mut bytes)
            .map_err(|e| format!("读取本地模型响应体失败: {}", e))?;
    }
    Ok((status, String::from_utf8_lossy(&bytes).into_owned()))
}

fn health_ok(port: u16) -> bool {
    http_request(port, "GET", "/health", &[], None, HEALTH_TIMEOUT)
        .is_ok_and(|(status, _)| (200..300).contains(&status))
}

/// Inspect discovered executables, GGUF files, and local server status.
pub fn ai_status(config: &AiConfig) -> AiStatus {
    let llama_exe = find_llama_exe(config).map(|p| p.to_string_lossy().into_owned());
    let models = scan_gguf(Path::new(&config.models_dir));
    let selected_model = resolve_model(config, &models).map(|(_, name)| name);
    let managed = managed_on_port(config.port);
    let running = managed || port_open(config.port);
    let ready = running && health_ok(config.port);
    AiStatus {
        llama_exe,
        models_dir: config.models_dir.clone(),
        models,
        selected_model,
        port: config.port,
        running,
        managed,
        ready,
    }
}

/// Reuse an already-listening server, or spawn a hidden managed llama-server.
/// Never kills a pre-existing external server.
pub fn ensure_server(config: &AiConfig) -> Result<AiStatus, String> {
    if port_open(config.port) || managed_on_port(config.port) {
        let mut status = ai_status(config);
        if status.running && !status.ready && port_open(config.port) {
            let deadline = Instant::now() + Duration::from_secs(3);
            while Instant::now() < deadline && !status.ready {
                thread::sleep(POLL_INTERVAL);
                status.ready = health_ok(config.port);
            }
        }
        return Ok(status);
    }

    let llama = find_llama_exe(config)
        .ok_or_else(|| "未找到 llama-server.exe，请在「本地 AI」设置中指定路径".to_string())?;
    let models = scan_gguf(Path::new(&config.models_dir));
    let (model_path, _) = resolve_model(config, &models).ok_or_else(|| {
        if config.model.as_deref().is_some_and(|m| !m.trim().is_empty()) {
            format!(
                "未在 {} 找到指定的 GGUF 模型：{}",
                config.models_dir,
                config.model.as_deref().unwrap_or_default()
            )
        } else {
            format!("未在 {} 找到 GGUF 模型", config.models_dir)
        }
    })?;

    let log_path = ensure_cache_dir()
        .map_err(|e| format!("无法创建日志目录: {}", e))?
        .join("logs")
        .join("llama-pulseboard.log");
    let log_display = log_path.to_string_lossy().into_owned();

    let args = vec![
        "serve".to_string(),
        "--model".to_string(),
        model_path.to_string_lossy().into_owned(),
        "--alias".to_string(),
        ALIAS.to_string(),
        "--host".to_string(),
        LLAMA_HOST.to_string(),
        "--port".to_string(),
        config.port.to_string(),
        "-c".to_string(),
        config.context_size.to_string(),
        "--parallel".to_string(),
        "1".to_string(),
        "-ngl".to_string(),
        config.n_gpu_layers.to_string(),
    ];
    let child = spawn_hidden(&llama, &args, &log_path)
        .map_err(|e| format!("启动本地模型服务失败: {}；请查看日志: {}", e, log_display))?;
    *lock_managed() = Some(ManagedServer {
        child,
        port: config.port,
    });

    let deadline = Instant::now() + STARTUP_TIMEOUT;
    loop {
        if health_ok(config.port) {
            let mut status = ai_status(config);
            status.running = true;
            status.managed = true;
            status.ready = true;
            return Ok(status);
        }
        {
            let mut guard = lock_managed();
            let exited = match guard.as_mut() {
                Some(state) if state.port == config.port => state.child.try_wait().ok().flatten(),
                _ => None,
            };
            if let Some(code) = exited {
                kill_managed(guard.take());
                return Err(format!(
                    "本地模型服务启动失败（退出码 {}），请查看日志: {}",
                    code, log_display
                ));
            }
        }
        if Instant::now() >= deadline {
            kill_managed(lock_managed().take());
            return Err(format!(
                "本地模型服务启动超时（30 秒），请查看日志: {}",
                log_display
            ));
        }
        thread::sleep(POLL_INTERVAL);
    }
}

/// Stop only the child spawned by Pulseboard.
pub fn stop_server() -> Result<AiStatus, String> {
    let stopped = lock_managed().take();
    kill_managed(stopped);
    Ok(ai_status(&load_config().ai))
}

/// Kill the managed child on application exit.
pub fn cleanup_on_exit() {
    kill_managed(lock_managed().take());
}

#[cfg(feature = "gui")]
fn load_project_bundle(
    project_id: &str,
) -> Result<(ProjectInfo, ProjectAssessment, Option<String>), String> {
    use super::db::Database;

    let db = Database::open_default().map_err(|e| format!("无法打开本地数据库: {}", e))?;
    let snapshot = db
        .load_snapshot()
        .map_err(|e| format!("无法读取项目快照: {}", e))?;
    let entry = snapshot
        .into_iter()
        .find(|d| d.project.id == project_id)
        .ok_or_else(|| format!("未找到项目：{}（请先执行一次扫描）", project_id))?;
    let notes = db
        .load_notes()
        .map_err(|e| format!("无法读取项目备注: {}", e))?;
    Ok((entry.project, entry.assessment, notes.get(project_id).cloned()))
}

#[cfg(not(feature = "gui"))]
fn load_project_bundle(
    project_id: &str,
) -> Result<(ProjectInfo, ProjectAssessment, Option<String>), String> {
    let cache: HashMap<String, ProjectInfo> = std::fs::read_to_string(scan_cache_path())
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default();
    let project = cache
        .get(project_id)
        .cloned()
        .ok_or_else(|| format!("未找到项目：{}（请先执行一次扫描）", project_id))?;
    let assessment = assess_all(
        std::slice::from_ref(&project),
        &load_rules(),
        chrono::Utc::now().timestamp(),
    )
    .pop()
    .map(|d| d.assessment)
    .ok_or_else(|| "无法评估项目状态".to_string())?;
    let note = load_config().notes.get(project_id).cloned();
    Ok((project, assessment, note))
}

fn clip(text: &str, max_chars: usize) -> String {
    text.chars().take(max_chars).collect()
}

fn build_prompt(project: &ProjectInfo, assessment: &ProjectAssessment, note: Option<&str>) -> String {
    let mut prompt = String::new();
    prompt.push_str(
        "你是 Pulseboard 的本地项目分析助手。请仅依据下面的信息，用简洁中文写 2~4 句项目现状总结，并给出一条可执行的下一步建议；不要编造事实，不要使用 Markdown 标题。\n",
    );
    prompt.push_str(&format!("项目名称：{}\n", clip(&project.name, 120)));
    prompt.push_str(&format!(
        "当前状态：{}（评分 {}）\n",
        assessment.status_label, assessment.score
    ));
    if !assessment.reasons.is_empty() {
        let reasons: Vec<String> = assessment
            .reasons
            .iter()
            .take(8)
            .map(|r| clip(r, 120))
            .collect();
        prompt.push_str(&format!("判断依据：{}\n", reasons.join("；")));
    }
    let git = &project.git;
    let last_commit = git
        .last_commit_message
        .as_deref()
        .map(|m| clip(m, 100))
        .unwrap_or_else(|| "无".to_string());
    prompt.push_str(&format!(
        "Git：仓库={}；分支={}；近30天提交={}；未提交文件={}；stash={}；最近提交={}\n",
        git.is_repo,
        git.branch.as_deref().unwrap_or("无"),
        git.commits_30d,
        git.dirty_files,
        git.stash_count,
        last_commit
    ));
    prompt.push_str(&format!("TODO 数量：{}\n", project.todo_count));
    if !project.todos.is_empty() {
        prompt.push_str("TODO 示例：\n");
        for todo in project.todos.iter().take(12) {
            prompt.push_str(&format!(
                "- [{}] {}:{} {}\n",
                clip(&todo.kind, 16),
                clip(&todo.file, 100),
                todo.line,
                clip(&todo.content, 120)
            ));
        }
    }
    if !project.structure.tech_stack.is_empty() {
        prompt.push_str(&format!(
            "技术栈：{}\n",
            project.structure.tech_stack.iter().take(10).cloned().collect::<Vec<_>>().join("、")
        ));
    }
    if !project.structure.languages.is_empty() {
        prompt.push_str(&format!(
            "主要语言：{}\n",
            project.structure.languages.iter().take(10).cloned().collect::<Vec<_>>().join("、")
        ));
    }
    if let Some(note) = note.map(str::trim).filter(|n| !n.is_empty()) {
        prompt.push_str(&format!("用户备注：{}\n", clip(note, 600)));
    }
    prompt
}

fn chat_request_body(system: &str, user: &str) -> String {
    json!({
        "model": ALIAS,
        "messages": [
            {"role": "system", "content": system},
            {"role": "user", "content": user}
        ],
        "temperature": 0.3,
        "max_tokens": 320,
        "stream": false
    })
    .to_string()
}

fn parse_chat_content(body: &str) -> Result<String, String> {
    let value: Value =
        serde_json::from_str(body).map_err(|e| format!("解析本地模型响应失败: {}", e))?;
    let content = value
        .get("choices")
        .and_then(Value::as_array)
        .and_then(|choices| choices.first())
        .and_then(|choice| choice.get("message"))
        .and_then(|message| message.get("content"))
        .and_then(Value::as_str)
        .ok_or_else(|| "本地模型响应缺少 choices[0].message.content".to_string())?;
    let summary: String = content.trim().chars().take(3000).collect();
    if summary.is_empty() {
        return Err("本地模型返回了空内容".to_string());
    }
    Ok(summary)
}

/// Analyze a scanned project using the on-demand local model.
pub fn analyze_project(config: &AiConfig, project_id: &str) -> Result<AiAnalysis, String> {
    let status = ensure_server(config)?;
    if !status.ready {
        return Err(format!(
            "本地模型服务未就绪（/health 未响应），请检查端口 {}",
            config.port
        ));
    }
    let (project, assessment, note) = load_project_bundle(project_id)?;
    let prompt = build_prompt(&project, &assessment, note.as_deref());
    let system = "你是本地运行的中文项目分析助手，回答须简洁、客观、可执行。";
    let payload = chat_request_body(system, &prompt);
    let (http_status, body) = http_request(
        config.port,
        "POST",
        "/v1/chat/completions",
        &[("Content-Type", "application/json")],
        Some(payload.as_bytes()),
        CHAT_TIMEOUT,
    )?;
    if !(200..300).contains(&http_status) {
        return Err(format!(
            "本地模型请求失败（HTTP {}）：{}",
            http_status,
            clip(body.trim(), 300)
        ));
    }
    let summary = parse_chat_content(&body)?;
    Ok(AiAnalysis {
        project_id: project_id.to_string(),
        model: status.selected_model.unwrap_or_else(|| ALIAS.to_string()),
        summary,
        created_at: chrono::Utc::now().timestamp(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::model::AppConfig;
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::time::{SystemTime, UNIX_EPOCH};
    #[cfg(feature = "gui")]
    use crate::core::model::{GitInfo, StructureInfo, TodoItem};
    #[cfg(feature = "gui")]
    use std::net::TcpListener;
    #[cfg(feature = "gui")]
    use std::sync::atomic::AtomicBool;
    #[cfg(feature = "gui")]
    use std::sync::Arc;

    static TEST_SEQ: AtomicU64 = AtomicU64::new(0);

    /// Unique scratch directory under the standard cache dir; cleaned up on drop.
    struct ScratchDir {
        path: PathBuf,
    }

    impl ScratchDir {
        fn new(tag: &str) -> Self {
            let base = ensure_cache_dir().expect("create cache dir");
            let n = TEST_SEQ.fetch_add(1, Ordering::Relaxed);
            let nanos = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos();
            let path = base.join(format!("ai-test-{}-{}-{}-{}", tag, std::process::id(), nanos, n));
            std::fs::create_dir_all(&path).expect("create scratch dir");
            Self { path }
        }

        fn write_gguf(&self, rel: &str) -> PathBuf {
            let file = self.path.join(rel);
            if let Some(parent) = file.parent() {
                std::fs::create_dir_all(parent).expect("create model subdir");
            }
            std::fs::write(&file, b"fake gguf").expect("write fake gguf");
            file
        }
    }

    impl Drop for ScratchDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.path);
        }
    }

    #[test]
    fn config_defaults_and_partial_json_deserialize() {
        let ai = AiConfig::default();
        assert!(!ai.enabled);
        assert_eq!(ai.llama_exe, None);
        assert_eq!(ai.models_dir, r"E:\AIModels");
        assert_eq!(ai.model, None);
        assert_eq!(ai.port, 9940);
        assert_eq!(ai.context_size, 4096);
        assert_eq!(ai.n_gpu_layers, 99);

        let app: AppConfig = serde_json::from_str(r#"{"roots":[]}"#).expect("parse AppConfig");
        assert_eq!(serde_json::to_value(&app.ai).unwrap(), serde_json::to_value(&ai).unwrap());

        let partial: AiConfig = serde_json::from_str(
            r#"{"enabled":true,"port":12345,"model":"gemma.gguf","unknown_field":1}"#,
        )
        .expect("parse partial AiConfig");
        assert!(partial.enabled);
        assert_eq!(partial.port, 12345);
        assert_eq!(partial.model.as_deref(), Some("gemma.gguf"));
        assert_eq!(partial.context_size, 4096);
        assert_eq!(partial.models_dir, r"E:\AIModels");

        let status = AiStatus::default();
        assert!(!status.running);
        assert!(!status.managed);
        assert!(!status.ready);
        assert_eq!(status.port, 9940);
        assert_eq!(status.models_dir, r"E:\AIModels");
    }

    #[test]
    fn gguf_discovery_selects_chat_and_excludes_mmproj_and_embeddings() {
        let dir = ScratchDir::new("models");
        dir.write_gguf("bge-m3/bge-m3-Q8_0.gguf");
        dir.write_gguf("bge-reranker-v2-m3/bge-reranker-v2-m3-Q8_0.gguf");
        dir.write_gguf("Gemma-4-12B/mmproj-gemma-4-12b.gguf");
        let inkling = dir.write_gguf("Inkling-2-Mini/Inkling-2-Mini-UD-IQ2_XXS.gguf");
        let gemma = dir.write_gguf("Gemma-4-12B/gemma-4-12b-it-qat-q4_0.gguf");
        dir.write_gguf("too/deep/nested/deep.gguf");

        let config = AiConfig {
            models_dir: dir.path.to_string_lossy().into_owned(),
            ..AiConfig::default()
        };
        let models = scan_gguf(Path::new(&config.models_dir));
        assert_eq!(models.len(), 5);
        assert!(models.windows(2).all(|w| w[0].path <= w[1].path));
        assert_eq!(
            models
                .iter()
                .filter(|m| m.is_mmproj)
                .map(|m| m.name.as_str())
                .collect::<Vec<_>>(),
            vec!["mmproj-gemma-4-12b.gguf"]
        );
        assert!(models.iter().all(|m| m.size_bytes > 0));

        let (selected, name) = resolve_model(&config, &models).expect("auto-pick chat model");
        assert_eq!(selected, gemma);
        assert_eq!(name, "gemma-4-12b-it-qat-q4_0.gguf");

        let explicit = AiConfig {
            model: Some("Inkling-2-Mini/Inkling-2-Mini-UD-IQ2_XXS.gguf".into()),
            ..config.clone()
        };
        assert_eq!(resolve_model(&explicit, &models).unwrap().0, inkling);
        let absolute = AiConfig {
            model: Some(inkling.to_string_lossy().into_owned()),
            ..config.clone()
        };
        assert_eq!(resolve_model(&absolute, &models).unwrap().0, inkling);
        let mmproj = AiConfig {
            model: Some("mmproj-gemma-4-12b.gguf".into()),
            ..config.clone()
        };
        assert!(resolve_model(&mmproj, &models).is_none());

        let status = ai_status(&config);
        assert_eq!(status.models.len(), 5);
        assert_eq!(status.selected_model.as_deref(), Some("gemma-4-12b-it-qat-q4_0.gguf"));
        assert!(!status.running);
        assert!(!status.managed);
    }

    #[test]
    fn parse_chat_content_handles_valid_and_invalid_responses() {
        let body = r#"{"choices":[{"message":{"role":"assistant","content":"  项目进展良好。  "}}]}"#;
        assert_eq!(parse_chat_content(body).unwrap(), "项目进展良好。");
        assert!(parse_chat_content(r#"{"choices":[]}"#).is_err());
        assert!(parse_chat_content("not json").is_err());
    }

    #[cfg(feature = "gui")]
    #[test]
    fn mock_local_server_handles_health_and_analyze_project() {
        use super::super::db::Database;
        use super::super::model::ProjectStatus;

        let dir = ScratchDir::new("mock");
        let model_file = dir.write_gguf("demo-chat.gguf");
        let config = AiConfig {
            models_dir: dir.path.to_string_lossy().into_owned(),
            model: Some("demo-chat.gguf".into()),
            ..AiConfig::default()
        };

        let listener = TcpListener::bind("127.0.0.1:0").expect("bind mock server");
        let port = listener.local_addr().unwrap().port();
        let config = AiConfig { port, ..config };
        let stop = Arc::new(AtomicBool::new(false));
        let seen_prompt = Arc::new(Mutex::new(String::new()));
        let stop_thread = Arc::clone(&stop);
        let prompt_out = Arc::clone(&seen_prompt);
        let server = thread::spawn(move || {
            while !stop_thread.load(Ordering::Relaxed) {
                let Ok((mut stream, _)) = listener.accept() else {
                    break;
                };
                let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
                let mut reader = BufReader::new(&mut stream);
                let mut head = String::new();
                let mut content_length = 0usize;
                loop {
                    let mut line = String::new();
                    if reader.read_line(&mut line).unwrap_or(0) == 0 {
                        break;
                    }
                    if line.trim().is_empty() {
                        break;
                    }
                    if let Some((k, v)) = line.trim().split_once(':') {
                        if k.eq_ignore_ascii_case("content-length") {
                            content_length = v.trim().parse().unwrap_or(0);
                        }
                    }
                    if head.is_empty() {
                        head = line.trim().to_string();
                    }
                }
                let mut payload = vec![0u8; content_length];
                let _ = reader.read_exact(&mut payload);
                let body = String::from_utf8_lossy(&payload).into_owned();
                let (status, response) = if head.starts_with("GET /health") {
                    ("200 OK", r#"{"status":"OK"}"#.to_string())
                } else if head.starts_with("POST /v1/chat/completions") {
                    let value: Value = serde_json::from_str(&body).unwrap_or_default();
                    assert_eq!(value["model"], "pulseboard");
                    assert_eq!(value["messages"][0]["role"], "system");
                    assert_eq!(value["messages"][1]["role"], "user");
                    assert_eq!(value["temperature"], 0.3);
                    assert_eq!(value["max_tokens"], 320);
                    assert_eq!(value["stream"], false);
                    *prompt_out.lock().unwrap_or_else(|e| e.into_inner()) =
                        value["messages"][1]["content"].as_str().unwrap_or_default().to_string();
                    ("200 OK", r#"{"choices":[{"message":{"content":"  总结：项目健康，建议先处理 TODO。  "}}]}"#.to_string())
                } else {
                    ("404 Not Found", "{}".to_string())
                };
                let http = format!(
                    "HTTP/1.1 {}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    status,
                    response.len(),
                    response
                );
                let _ = stream.write_all(http.as_bytes());
                let _ = stream.flush();
            }
        });

        let project_id = format!("ai-mock-test-{}-{}", std::process::id(), TEST_SEQ.fetch_add(1, Ordering::Relaxed));
        let project = ProjectInfo {
            id: project_id.clone(),
            name: "Pulseboard 测试项目".into(),
            path: "E:/work/pulseboard-test".into(),
            markers: vec!["Cargo.toml".into()],
            git: GitInfo {
                is_repo: true,
                branch: Some("main".into()),
                commits_30d: 9,
                dirty_files: 3,
                stash_count: 1,
                last_commit_message: Some("feat: add ai".into()),
                ..GitInfo::default()
            },
            todos: vec![TodoItem {
                file: "src/main.rs".into(),
                line: 42,
                kind: "TODO".into(),
                content: "补齐单元测试".into(),
            }],
            todo_count: 1,
            structure: StructureInfo {
                languages: vec!["Rust".into()],
                tech_stack: vec!["Tauri".into()],
                ..StructureInfo::default()
            },
            last_modified: None,
            fingerprint: String::new(),
            cached: false,
            scanned_at: 1_700_000_000,
            error: None,
        };
        let assessment = ProjectAssessment {
            status: ProjectStatus::Active,
            status_label: ProjectStatus::Active.label().to_string(),
            score: 35,
            reasons: vec!["近期活跃".into()],
        };
        {
            let db = Database::open_default().expect("open default db");
            drop(db);
            // Insert only this test's row so existing user data is untouched.
            let conn = rusqlite::Connection::open(super::super::paths::db_path()).unwrap();
            conn.execute(
                "INSERT OR REPLACE INTO projects
                    (id, name, path, status, score, data_json, assessment_json, scanned_at)
                 VALUES (?1, ?2, ?3, 'active', 35, ?4, ?5, 1700000000)",
                rusqlite::params![
                    project.id,
                    project.name,
                    project.path,
                    serde_json::to_string(&project).unwrap(),
                    serde_json::to_string(&assessment).unwrap(),
                ],
            )
            .unwrap();
            conn.execute(
                "INSERT OR REPLACE INTO notes (project_id, content, updated_at) VALUES (?1, ?2, 1700000000)",
                rusqlite::params![project_id, "下周发布测试版"],
            )
            .unwrap();
        }

        let analysis = analyze_project(&config, &project_id).expect("analyze via mock");
        assert_eq!(analysis.project_id, project_id);
        assert_eq!(analysis.model, "demo-chat.gguf");
        assert_eq!(analysis.summary, "总结：项目健康，建议先处理 TODO。");
        assert!(analysis.created_at > 0);
        let prompt = seen_prompt.lock().unwrap_or_else(|e| e.into_inner()).clone();
        assert!(prompt.contains("Pulseboard 测试项目"));
        assert!(prompt.contains("活跃中"));
        assert!(prompt.contains("补齐单元测试"));
        assert!(prompt.contains("Tauri"));
        assert!(prompt.contains("下周发布测试版"));

        // Clean up only the rows created by this test.
        {
            let conn = rusqlite::Connection::open(super::super::paths::db_path()).unwrap();
            conn.execute("DELETE FROM projects WHERE id = ?1", [&project_id])
                .unwrap();
            conn.execute("DELETE FROM notes WHERE project_id = ?1", [&project_id])
                .unwrap();
        }
        // Mock server must be reused, never owned/killed by Pulseboard.
        let status = ai_status(&config);
        assert!(status.running);
        assert!(!status.managed);
        assert!(status.ready);
        assert!(model_file.is_file());

        stop.store(true, Ordering::Relaxed);
        let _ = TcpStream::connect_timeout(
            &format!("127.0.0.1:{}", port).parse().unwrap(),
            Duration::from_millis(200),
        );
        let _ = server.join();
    }
}

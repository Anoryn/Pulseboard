use pulseboard_core::core::model::IgnoreConfig;
use pulseboard_core::core::paths::{
    begin_scan, cache_dir, config_path, load_config, normalize_path, rules_path,
    system_drive_warning, ConfigEdit,
};
use pulseboard_core::core::rules::read_rules_from;
use pulseboard_core::core::scanner::scan_with_config;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let command = args.first().map(|s| s.as_str()).unwrap_or("scan");
    let rest = if args.is_empty() {
        &args[..]
    } else {
        &args[1..]
    };

    let result = run(command, rest);
    if let Err(e) = result {
        eprintln!("错误: {}", e);
        std::process::exit(1);
    }
}

fn run(command: &str, rest: &[String]) -> Result<(), String> {
    match command {
        "scan" => cmd_scan(rest),
        "roots" => cmd_roots(rest),
        "ignore" => cmd_ignore(rest),
        "config" => {
            let mut cfg = load_config()?;
            cfg.rules = read_rules_from(&rules_path()).map_err(|e| format!("无法读取规则：{e}"))?;
            // A non-GUI CLI has no SQLite dependency. Do not present an old
            // config.json note mirror as the current dashboard.
            let mut cfg = serde_json::to_value(cfg).map_err(|e| e.to_string())?;
            cfg.as_object_mut().unwrap().remove("notes");
            if let Some(w) = system_drive_warning() {
                eprintln!("{}", w);
            }
            println!(
                "{}",
                serde_json::to_string_pretty(&serde_json::json!({
                    "cache_dir": normalize_path(&cache_dir()),
                    "config_file": normalize_path(&config_path()),
                    "config": cfg,
                }))
                .unwrap()
            );
            Ok(())
        }
        "help" | "-h" | "--help" => {
            print_help();
            Ok(())
        }
        other => Err(format!("未知命令: {}（使用 help 查看用法）", other)),
    }
}

fn print_help() {
    println!(
        "Pulseboard CLI (M1)\n\
         用法:\n\
           pulseboard-cli scan [--root <dir>]... [--ignore-path <dir>]... [--ignore-name <name>]... [--full|--incremental] [--pretty] [--save-roots]\n\
           pulseboard-cli roots list | add <dir> | remove <dir>\n\
           pulseboard-cli ignore list | add-path <dir> | add-name <name> | remove-path <dir> | remove-name <name>\n\
           pulseboard-cli config\n\
         数据目录: {}\n\
         配置文件: {}",
        normalize_path(&cache_dir()),
        normalize_path(&config_path())
    );
}

fn values(rest: &[String], flag: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < rest.len() {
        if rest[i] == flag {
            if let Some(v) = rest.get(i + 1) {
                out.push(v.clone());
                i += 2;
                continue;
            }
        } else if let Some(v) = rest[i].strip_prefix(&format!("{}=", flag)) {
            out.push(v.to_string());
        }
        i += 1;
    }
    out
}

fn has_flag(rest: &[String], flag: &str) -> bool {
    rest.iter().any(|a| a == flag)
}

fn cmd_scan(rest: &[String]) -> Result<(), String> {
    let _scan = begin_scan()?;
    let cli_roots = values(rest, "--root");
    let mut config = if !cli_roots.is_empty() && has_flag(rest, "--save-roots") {
        let mut edit = ConfigEdit::begin()?;
        edit.config.roots = cli_roots
            .iter()
            .map(|r| normalize_path(std::path::Path::new(r)))
            .collect();
        edit.save()?;
        edit.config
    } else {
        let mut config = load_config()?;
        if !cli_roots.is_empty() {
            config.roots = cli_roots;
        }
        config
    };
    // One-off scan exclusions do not change the saved ignore list.
    config.ignore.paths.extend(values(rest, "--ignore-path"));
    config.ignore.names.extend(values(rest, "--ignore-name"));
    let result = scan_with_config(&config, !has_flag(rest, "--full"));
    let pretty = has_flag(rest, "--pretty");
    let json = if pretty {
        serde_json::to_string_pretty(&result)
    } else {
        serde_json::to_string(&result)
    }
    .map_err(|e| e.to_string())?;
    println!("{}", json);
    for w in &result.warnings {
        eprintln!("{}", w);
    }
    if result.root_count == 0 {
        eprintln!("提示：尚未配置项目根目录。使用 `pulseboard-cli roots add <dir>` 或 `pulseboard-cli scan --root <dir>`。");
    }
    Ok(())
}

fn cmd_roots(rest: &[String]) -> Result<(), String> {
    let sub = rest.first().map(|s| s.as_str()).unwrap_or("list");
    if sub == "list" {
        println!(
            "{}",
            serde_json::to_string_pretty(&load_config()?.roots).unwrap()
        );
        return Ok(());
    }
    let mut edit = ConfigEdit::begin()?;
    match sub {
        "add" => {
            let target = rest
                .get(1)
                .ok_or_else(|| "roots add 需要目录参数".to_string())?;
            let norm = normalize_path(std::path::Path::new(target));
            if !edit.config.roots.contains(&norm) {
                edit.config.roots.push(norm.clone());
                edit.save()?;
            }
            println!("已添加根目录: {}", norm);
        }
        "remove" => {
            let target = rest
                .get(1)
                .ok_or_else(|| "roots remove 需要目录参数".to_string())?;
            let norm = normalize_path(std::path::Path::new(target));
            edit.config.roots.retain(|r| r != &norm);
            edit.save()?;
            println!("已移除根目录: {}", norm);
        }
        _ => return Err(format!("未知 roots 子命令: {}", sub)),
    }
    Ok(())
}

fn cmd_ignore(rest: &[String]) -> Result<(), String> {
    let sub = rest.first().map(|s| s.as_str()).unwrap_or("list");
    if sub == "list" {
        println!(
            "{}",
            serde_json::to_string_pretty(&load_config()?.ignore).unwrap()
        );
        return Ok(());
    }
    let mut edit = ConfigEdit::begin()?;
    let mut changed = false;
    match sub {
        "add-path" | "remove-path" => {
            let target = rest.get(1).ok_or_else(|| format!("{} 需要路径参数", sub))?;
            let norm = normalize_path(std::path::Path::new(target));
            let IgnoreConfig { paths, .. } = &mut edit.config.ignore;
            if sub == "add-path" {
                if !paths.contains(&norm) {
                    paths.push(norm);
                    changed = true;
                }
            } else {
                let before = paths.len();
                paths.retain(|p| p != &norm);
                changed = paths.len() != before;
            }
        }
        "add-name" | "remove-name" => {
            let name = rest.get(1).ok_or_else(|| format!("{} 需要名称参数", sub))?;
            let IgnoreConfig { names, .. } = &mut edit.config.ignore;
            if sub == "add-name" {
                if !names.contains(name) {
                    names.push(name.clone());
                    changed = true;
                }
            } else {
                let before = names.len();
                names.retain(|n| n != name);
                changed = names.len() != before;
            }
        }
        _ => return Err(format!("未知 ignore 子命令: {}", sub)),
    }
    if changed {
        edit.save()?;
    }
    println!(
        "{}",
        serde_json::to_string_pretty(&edit.config.ignore).unwrap()
    );
    Ok(())
}

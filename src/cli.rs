//! 命令行入口：serve（默认，启动本地 Web 应用）/ compress / decompress / demo。

use std::fs::{self, File};
use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};

use crate::engine::{self, DEFAULT_RATIO, DEMO_SIZE};
use crate::server::{self, ServeOptions, MAX_TARGET};
use crate::{human, outln, parse_size, ALGO_VERSION, APP_NAME, APP_VERSION};

const HELP: &str = "\
BloatCodec —— 越压越大的“压缩”算法（输出仍是标准 gz/zip，可被普通软件解压）

用法：
  bloatcodec                              启动本地 Web 应用（默认，自动打开浏览器）
  bloatcodec serve [选项]                 启动本地 Web 服务
      --port <端口>                       起始端口（默认 8765，被占用自动顺延）
      --no-browser                        不自动打开浏览器
      --max-target <体积>                 目标体积上限，如 512M、2G（默认 512M）
  bloatcodec compress <源文件> [选项]     把文件“压缩”得更大
      -o, --output <文件>                 输出文件（默认 源文件 + .gz/.zip）
      -f, --format <gz|zip>               输出格式（默认 gz）
      --size <体积>                       目标体积，如 8M、512K
      --ratio <倍率>                      目标膨胀倍率，如 5000（与 --size 二选一）
  bloatcodec decompress <压缩包> [-o <文件>]   用标准解码逻辑还原文件
  bloatcodec demo [--size <体积>]         生成演示文件并做端到端校验（默认 8M）
  bloatcodec --version | --help           版本 / 帮助
";

pub fn cli_main() -> i32 {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.is_empty() {
        return server::serve(ServeOptions {
            port: 8765,
            no_browser: false,
            max_target: MAX_TARGET,
        });
    }
    match args[0].as_str() {
        "serve" | "gui" | "web" | "app" => cmd_serve(&args[1..]),
        "compress" | "c" => cmd_compress(&args[1..]),
        "decompress" | "d" | "uncompress" => cmd_decompress(&args[1..]),
        "demo" => cmd_demo(&args[1..]),
        "--version" | "-V" | "version" => {
            outln!("{} {}（{} · Rust）", APP_NAME, APP_VERSION, ALGO_VERSION);
            0
        }
        "--help" | "-h" | "help" => {
            outln!("{}", HELP);
            0
        }
        other => {
            outln!("未知命令：{}", other);
            outln!("{}", HELP);
            2
        }
    }
}

fn take_value(args: &[String], i: &mut usize, flag: &str) -> Result<String, String> {
    let cur = &args[*i];
    if let Some((_, v)) = cur.split_once('=') {
        return Ok(v.to_string());
    }
    *i += 1;
    args.get(*i)
        .cloned()
        .ok_or_else(|| format!("{} 缺少参数", flag))
}

fn cmd_serve(args: &[String]) -> i32 {
    let mut port: u16 = 8765;
    let mut no_browser = false;
    let mut max_target: u64 = MAX_TARGET;
    let mut i = 0usize;
    while i < args.len() {
        let a = args[i].as_str();
        let key = a.split('=').next().unwrap_or(a);
        match key {
            "--port" => match take_value(args, &mut i, "--port").and_then(|v| {
                v.parse::<u16>().map_err(|_| "--port 无效".to_string())
            }) {
                Ok(v) => port = v,
                Err(e) => {
                    outln!("{}", e);
                    return 2;
                }
            },
            "--no-browser" => no_browser = true,
            "--max-target" => match take_value(args, &mut i, "--max-target").and_then(|v| parse_size(&v)) {
                Ok(v) => max_target = v,
                Err(e) => {
                    outln!("{}", e);
                    return 2;
                }
            },
            "--help" | "-h" => {
                outln!("{}", HELP);
                return 0;
            }
            other => {
                outln!("未知参数：{}", other);
                return 2;
            }
        }
        i += 1;
    }
    server::serve(ServeOptions {
        port,
        no_browser,
        max_target,
    })
}

fn resolve_target(data_len: u64, size: Option<u64>, ratio: Option<f64>) -> u64 {
    match size {
        Some(s) => s,
        None => {
            let r = ratio.unwrap_or(DEFAULT_RATIO);
            ((data_len as f64) * r).round() as u64
        }
    }
}

fn report(src: &str, src_len: u64, out: &str, out_len: u64, detail: &str, ok: bool) -> bool {
    let ratio = if src_len == 0 {
        "∞（源文件为空）".to_string()
    } else {
        format!("{:.1}x", out_len as f64 / src_len as f64)
    };
    outln!("  源文件      : {}  ({})", src, human(src_len));
    outln!("  压缩后      : {}  ({})  [{}]", out, human(out_len), detail);
    outln!("  膨胀倍率    : {}", ratio);
    outln!(
        "  标准解码校验: {}  (解压还原 {}, SHA-256 {})",
        if ok { "通过 ✓" } else { "失败 ✗" },
        if ok {
            human(src_len)
        } else {
            "?".to_string()
        },
        if ok { "一致" } else { "不一致" }
    );
    ok
}

fn cmd_compress(args: &[String]) -> i32 {
    let mut src: Option<String> = None;
    let mut output: Option<String> = None;
    let mut format = "gz".to_string();
    let mut size: Option<u64> = None;
    let mut ratio: Option<f64> = None;
    let mut i = 0usize;
    while i < args.len() {
        let a = args[i].as_str();
        let key = a.split('=').next().unwrap_or(a);
        match key {
            "-o" | "--output" => match take_value(args, &mut i, key) {
                Ok(v) => output = Some(v),
                Err(e) => {
                    outln!("{}", e);
                    return 2;
                }
            },
            "-f" | "--format" => match take_value(args, &mut i, key) {
                Ok(v) => format = v.to_lowercase(),
                Err(e) => {
                    outln!("{}", e);
                    return 2;
                }
            },
            "--size" => match take_value(args, &mut i, key).and_then(|v| parse_size(&v)) {
                Ok(v) => size = Some(v),
                Err(e) => {
                    outln!("{}", e);
                    return 2;
                }
            },
            "--ratio" => match take_value(args, &mut i, key).and_then(|v| {
                v.parse::<f64>()
                    .map_err(|_| "--ratio 无效".to_string())
                    .and_then(|r| {
                        if r > 0.0 && r.is_finite() {
                            Ok(r)
                        } else {
                            Err("膨胀倍率必须大于 0".to_string())
                        }
                    })
            }) {
                Ok(v) => ratio = Some(v),
                Err(e) => {
                    outln!("{}", e);
                    return 2;
                }
            },
            "--help" | "-h" => {
                outln!("{}", HELP);
                return 0;
            }
            _ if a.starts_with('-') && a != "-" => {
                outln!("未知参数：{}", a);
                return 2;
            }
            _ => {
                if src.is_none() {
                    src = Some(a.to_string());
                } else {
                    outln!("多余的参数：{}", a);
                    return 2;
                }
            }
        }
        i += 1;
    }
    let Some(src) = src else {
        outln!("缺少源文件。用法：bloatcodec compress <源文件> [选项]");
        return 2;
    };
    if format != "gz" && format != "zip" {
        outln!("format 只能是 gz 或 zip");
        return 2;
    }
    let source_len = match fs::metadata(&src) {
        Ok(m) => m.len(),
        Err(e) => {
            outln!("无法读取 {}：{}", src, e);
            return 1;
        }
    };
    let target = resolve_target(source_len, size, ratio);
    let name = Path::new(&src)
        .file_name()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| "file.bin".to_string());
    let out = output.unwrap_or_else(|| {
        format!("{}{}", src, if format == "gz" { ".gz" } else { ".zip" })
    });

    // 全程流式：源文件多大都不读进内存
    let write_result = (|| -> std::io::Result<(u64, String, u64, String)> {
        if format == "gz" {
            let mut fh = BufWriter::with_capacity(1 << 20, File::create(&out)?);
            let (total, members, size, sha) =
                engine::write_gz_file(Path::new(&src), target, &mut fh, None)?;
            fh.flush()?;
            Ok((
                total,
                format!("gzip, 1 个数据成员 + {} 个空成员", members),
                size,
                sha,
            ))
        } else {
            let mut fh = engine::create_rw(Path::new(&out))?;
            let (total, pad, size, sha) =
                engine::write_zip_file(Path::new(&src), &name, target, &mut fh)?;
            fh.flush()?;
            Ok((
                total,
                format!("zip, 前缀膨胀区 {}", human(pad)),
                size,
                sha,
            ))
        }
    })();
    let (out_len, detail, written_size, source_sha) = match write_result {
        Ok(v) => v,
        Err(e) => {
            let _ = fs::remove_file(&out);
            outln!("写入失败：{}", e);
            return 1;
        }
    };
    let ok = engine::verify_file(Path::new(&out), &format, &source_sha);
    if report(&src, written_size, &out, out_len, &detail, ok) {
        0
    } else {
        1
    }
}

fn cmd_decompress(args: &[String]) -> i32 {
    let mut src: Option<String> = None;
    let mut output: Option<String> = None;
    let mut i = 0usize;
    while i < args.len() {
        let a = args[i].as_str();
        let key = a.split('=').next().unwrap_or(a);
        match key {
            "-o" | "--output" => match take_value(args, &mut i, key) {
                Ok(v) => output = Some(v),
                Err(e) => {
                    outln!("{}", e);
                    return 2;
                }
            },
            "--help" | "-h" => {
                outln!("{}", HELP);
                return 0;
            }
            _ if a.starts_with('-') && a != "-" => {
                outln!("未知参数：{}", a);
                return 2;
            }
            _ => {
                if src.is_none() {
                    src = Some(a.to_string());
                } else {
                    outln!("多余的参数：{}", a);
                    return 2;
                }
            }
        }
        i += 1;
    }
    let Some(src) = src else {
        outln!("缺少压缩包。用法：bloatcodec decompress <压缩包> [-o <文件>]");
        return 2;
    };
    let out = output.unwrap_or_else(|| {
        let lower = src.to_lowercase();
        if lower.ends_with(".gz") {
            src[..src.len() - 3].to_string()
        } else if lower.ends_with(".zip") {
            src[..src.len() - 4].to_string()
        } else {
            format!("{}.restored", src)
        }
    });
    let archive_size = fs::metadata(&src).map(|m| m.len()).unwrap_or(0);
    match engine::decode_file(Path::new(&src), Path::new(&out)) {
        Ok((fmt, size, inner, _sha)) => {
            outln!(
                "  格式        : {}{}",
                fmt,
                if inner.is_empty() {
                    String::new()
                } else {
                    format!("（内部文件 {}）", inner)
                }
            );
            outln!("  输入        : {}  ({})", src, human(archive_size));
            outln!("  输出        : {}  ({})", out, human(size));
            0
        }
        Err(e) => {
            outln!("解压失败：{}", e);
            1
        }
    }
}

const DEMO_TEXT: &str = "BloatCodec BC-1 演示文件\n\
这个文件只有几百字节，但经过「膨胀压缩」之后，\n\
它会变成一个 8 MiB 的合法压缩包，而且任何解压软件都能把它原样还原。\n\
别人压缩是为了省空间，我压缩是为了占空间。\n\
—— 越压越大，一个字节都不少。\n";

fn cmd_demo(args: &[String]) -> i32 {
    let mut size: u64 = DEMO_SIZE;
    let mut i = 0usize;
    while i < args.len() {
        let a = args[i].as_str();
        let key = a.split('=').next().unwrap_or(a);
        match key {
            "--size" => match take_value(args, &mut i, key).and_then(|v| parse_size(&v)) {
                Ok(v) => size = v,
                Err(e) => {
                    outln!("{}", e);
                    return 2;
                }
            },
            "--help" | "-h" => {
                outln!("{}", HELP);
                return 0;
            }
            other => {
                outln!("未知参数：{}", other);
                return 2;
            }
        }
        i += 1;
    }

    let demo_dir: PathBuf = server::data_dir().join("demo");
    if let Err(e) = fs::create_dir_all(&demo_dir) {
        outln!("无法创建演示目录 {}：{}", demo_dir.display(), e);
        return 1;
    }
    let src_path = demo_dir.join("source.txt");
    let data = DEMO_TEXT.as_bytes().to_vec();
    if let Err(e) = fs::write(&src_path, &data) {
        outln!("写入失败：{}", e);
        return 1;
    }
    outln!(
        "{} {} · 演示（目标体积 {}）\n",
        APP_NAME,
        APP_VERSION,
        human(size)
    );
    let mut all_ok = true;
    for fmt in ["gz", "zip"] {
        let out_path = demo_dir.join(format!("source.txt.{}", fmt));
        let write_result = (|| -> std::io::Result<(u64, String)> {
            if fmt == "gz" {
                let mut fh = BufWriter::with_capacity(1 << 20, File::create(&out_path)?);
                let (total, members) = engine::write_gz(&data, size, &mut fh)?;
                fh.flush()?;
                Ok((total, format!("gzip, 1 个数据成员 + {} 个空成员", members)))
            } else {
                let mut fh = engine::create_rw(&out_path)?;
                let (total, pad) = engine::write_zip(&data, "source.txt", size, &mut fh)?;
                fh.flush()?;
                Ok((total, format!("zip, 前缀膨胀区 {}", human(pad))))
            }
        })();
        let (out_len, detail) = match write_result {
            Ok(v) => v,
            Err(e) => {
                outln!("[{} 模式] 写入失败：{}", fmt.to_uppercase(), e);
                all_ok = false;
                continue;
            }
        };
        let restored_path = demo_dir.join(format!("restored_from_{}.txt", fmt));
        let ok = match engine::decode_file(&out_path, &restored_path) {
            Ok((_, _, _, sha)) => sha == engine::sha256_hex(&data),
            Err(_) => false,
        };
        outln!("[{} 模式]", fmt.to_uppercase());
        all_ok &= report(
            &src_path.to_string_lossy(),
            data.len() as u64,
            &out_path.to_string_lossy(),
            out_len,
            &detail,
            ok,
        );
        outln!();
    }
    outln!("演示文件已生成在: {}", demo_dir.display());
    if all_ok {
        0
    } else {
        1
    }
}

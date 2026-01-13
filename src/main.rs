use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use anyhow::{Context, Result};
use clap::Parser;
use rand::Rng;
use rayon::prelude::*;
use resvg::{tiny_skia, usvg};

#[derive(Parser, Debug)]
#[command(author, version, about, long_about = None)]
struct Args {
    /// SVGファイルがあるソースディレクトリ
    #[arg(short, long, default_value = "source")]
    source: PathBuf,

    /// エフェクトファイル（XMLフラグメント）があるディレクトリ
    #[arg(short, long, default_value = "effects")]
    effects: PathBuf,

    /// 背景パターンファイルがあるディレクトリ
    #[arg(short, long, default_value = "background")]
    background: PathBuf,

    /// 出力先ディレクトリ
    #[arg(short, long, default_value = "out")]
    out: PathBuf,

    /// 各ソース画像に対して生成するバリエーション数
    #[arg(short, long, default_value_t = 5)]
    count: usize,

    /// 1ディレクトリあたりの最大ファイル数
    #[arg(short = 'm', long, default_value_t = 100)]
    max_per_dir: usize,
}

fn main() -> Result<()> {
    let args = Args::parse();

    if args.out.exists() {
        let entries = fs::read_dir(&args.out)?;
        if entries.count() > 0 {
            eprintln!("Warning: Output directory '{:?}' is not empty. Files may be mixed.", args.out);
        }
    } else {
        fs::create_dir_all(&args.out)?;
    }

    let effect_templates = load_effects(&args.effects)?;
    let bg_templates = load_effects(&args.background)?;
    let source_files = fs::read_dir(&args.source)?
        .filter_map(|entry| entry.ok())
        .filter(|entry| entry.path().extension().map_or(false, |ext| ext == "svg"))
        .collect::<Vec<_>>();

    let mut font_db = usvg::fontdb::Database::new();
    font_db.load_system_fonts();
    let font_db = Arc::new(font_db);

    let counter = AtomicUsize::new(0);

    source_files.into_par_iter().try_for_each(|source_entry| {
        let source_path = source_entry.path();
        let source_name = source_path.file_stem().unwrap().to_string_lossy().to_string();
        let svg_content = fs::read_to_string(&source_path)?;

        (0..args.count).into_par_iter().try_for_each(|i| {
            for (effect_name, template) in &effect_templates {
                let bg_list = if bg_templates.is_empty() {
                    vec![("none".to_string(), "".to_string())]
                } else {
                    bg_templates.clone()
                };

                for (bg_name, bg_template) in &bg_list {
                    let total_idx = counter.fetch_add(1, Ordering::SeqCst);
                    let chunk_id = total_idx / args.max_per_dir;
                    let chunk_dir = args.out.join(format!("part_{:03}", chunk_id));
                    
                    if !chunk_dir.exists() {
                        // 並列実行されるため、作成に失敗しても既に存在していればOK
                        let _ = fs::create_dir_all(&chunk_dir);
                    }

                    let effect_id = format!("{}_{}_{}", bg_name, effect_name, i);
                    let output_filename = if bg_name == "none" {
                        format!("{}_{}_{}.png", source_name, effect_name, i)
                    } else {
                        format!("{}_{}_{}_{}.png", source_name, bg_name, effect_name, i)
                    };
                    let output_path = chunk_dir.join(&output_filename);

                    let processed_svg = apply_effect(&svg_content, template, bg_template, &effect_id)
                        .with_context(|| format!("Failed to apply effect '{}' with bg '{}' to '{}' (variation {})", effect_name, bg_name, source_name, i))?;

                    render_svg(&processed_svg, &output_path, &font_db)
                        .with_context(|| format!("Failed to render SVG for '{}'", output_filename))?;

                    println!("Generated: {:?}", output_path);
                }
            }
            Ok::<(), anyhow::Error>(())
        })
    })?;

    Ok(())
}

fn load_effects(dir: &Path) -> Result<Vec<(String, String)>> {
    let mut effects = Vec::new();
    if !dir.exists() {
        return Ok(effects);
    }

    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let path = entry.path();
        if path.is_file() {
            let name = path.file_stem().unwrap().to_string_lossy().to_string();
            let content = fs::read_to_string(&path)?;
            effects.push((name, content));
        }
    }
    Ok(effects)
}

fn apply_effect(svg_content: &str, effect_template: &str, bg_template: &str, effect_id: &str) -> Result<String> {
    let mut rng = rand::thread_rng();
    
    // プレースホルダの置換 (エフェクト)
    let mut effect_xml = effect_template.replace("{{ID}}", effect_id);
    
    // プレースホルダの置換 (背景)
    let mut bg_xml = bg_template.replace("{{ID}}", effect_id);

    // 簡易的なプレースホルダ置換 {{RANDOM_MIN_MAX}}
    for target_xml in [&mut effect_xml, &mut bg_xml] {
        while let Some(start) = target_xml.find("{{RANDOM_") {
            if let Some(end) = target_xml[start..].find("}}") {
                let placeholder = &target_xml[start..start + end + 2];
                let parts: Vec<&str> = placeholder[9..placeholder.len() - 2].split('_').collect();
                if parts.len() == 2 {
                    if let (Ok(min), Ok(max)) = (parts[0].parse::<f64>(), parts[1].parse::<f64>()) {
                        let val = rng.gen_range(min..max);
                        *target_xml = target_xml.replace(placeholder, &val.to_string());
                        continue;
                    }
                }
            }
            break; 
        }
    }
    
    let mut doc = svg_content.to_string();
    
    // <defs>タグの挿入（なければ追加）
    if !doc.contains("<defs>") {
        if let Some(pos) = doc.find("<svg") {
            if let Some(end_of_svg_tag) = doc[pos..].find(">") {
                doc.insert_str(pos + end_of_svg_tag + 1, "\n<defs>\n</defs>");
            }
        }
    }
    
    // defsにエフェクトと背景パターン定義を追加
    if let Some(pos) = doc.find("</defs>") {
        if !effect_xml.is_empty() {
            doc.insert_str(pos, &format!("{}\n", effect_xml));
        }
        if !bg_xml.is_empty() {
            // もう一度posを探す必要がある（effect_xml挿入で位置が変わったため）
            if let Some(new_pos) = doc.find("</defs>") {
                doc.insert_str(new_pos, &format!("{}\n", bg_xml));
            }
        }
    }

    // SVGのサイズ情報を取得 (width, height, viewBoxから)
    let (width, height) = {
        let root = roxmltree::Document::parse(svg_content)?;
        let svg = root.root_element();
        let w = svg.attribute("width").and_then(|v| v.parse::<f64>().ok());
        let h = svg.attribute("height").and_then(|v| v.parse::<f64>().ok());
        
        if let (Some(w), Some(h)) = (w, h) {
            (w, h)
        } else if let Some(vb) = svg.attribute("viewBox") {
            let parts: Vec<&str> = vb.split_whitespace().collect();
            if parts.len() == 4 {
                (parts[2].parse::<f64>().unwrap_or(200.0), parts[3].parse::<f64>().unwrap_or(200.0))
            } else {
                (200.0, 200.0)
            }
        } else {
            (200.0, 200.0)
        }
    };

    // id="target" を探す
    let target_pattern = "id=\"target\"";
    if let Some(pos) = doc.find(target_pattern) {
        // 背景の挿入 (g#targetの最初の子要素として)
        if !bg_xml.is_empty() {
            if let Some(opening_bracket_rel_pos) = doc[pos..].find(">") {
                let opening_bracket_pos = pos + opening_bracket_rel_pos;
                let insert_bg_pos = opening_bracket_pos + 1;
                let bg_rect = format!("\n<rect width=\"{}\" height=\"{}\" fill=\"url(#bg-{})\" stroke-width=\"0\" />", width, height, effect_id);
                doc.insert_str(insert_bg_pos, &bg_rect);
            }
        }

        // フィルターまたはトランスフォームの適用
        // 背景挿入後に再度位置を確認
        if let Some(new_pos) = doc.find(target_pattern) {
            let insert_attr_pos = new_pos + target_pattern.len();
            
            // テンプレートに <filter という文字列が含まれていればフィルターとして適用
            if effect_xml.contains("<filter") {
                doc.insert_str(insert_attr_pos, &format!(" filter=\"url(#effect-{})\"", effect_id));
            }
            
            // テンプレートに <transform という独自タグが含まれていれば、その中身をtransform属性として適用
            if let Some(t_start) = effect_xml.find("<transform>") {
                if let Some(t_end) = effect_xml[t_start..].find("</transform>") {
                    let transform_val = &effect_xml[t_start + 11..t_start + t_end];
                    doc.insert_str(insert_attr_pos, &format!(" transform=\"{}\"", transform_val.trim()));
                }
            }
        }
    }

    Ok(doc)
}

fn render_svg(svg_content: &str, output_path: &Path, font_db: &Arc<usvg::fontdb::Database>) -> Result<()> {
    let mut options = usvg::Options::default();
    options.fontdb = Arc::clone(font_db);
    let rtree = usvg::Tree::from_str(svg_content, &options)?;

    let pixmap_size = rtree.size().to_int_size();
    let mut pixmap = tiny_skia::Pixmap::new(pixmap_size.width(), pixmap_size.height())
        .context("Failed to create pixmap")?;

    resvg::render(&rtree, tiny_skia::Transform::default(), &mut pixmap.as_mut());

    pixmap.save_png(output_path)?;
    Ok(())
}

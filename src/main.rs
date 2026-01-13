use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use anyhow::{Context, Result};
use clap::Parser;
use rand::Rng;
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

    /// 出力先ディレクトリ
    #[arg(short, long, default_value = "out")]
    out: PathBuf,

    /// 各ソース画像に対して生成するバリエーション数
    #[arg(short, long, default_value_t = 5)]
    count: usize,
}

fn main() -> Result<()> {
    let args = Args::parse();

    if !args.out.exists() {
        fs::create_dir_all(&args.out)?;
    }

    let effect_templates = load_effects(&args.effects)?;
    let source_files = fs::read_dir(&args.source)?
        .filter_map(|entry| entry.ok())
        .filter(|entry| entry.path().extension().map_or(false, |ext| ext == "svg"))
        .collect::<Vec<_>>();

    let mut font_db = usvg::fontdb::Database::new();
    font_db.load_system_fonts();

    for source_entry in source_files {
        let source_path = source_entry.path();
        let source_name = source_path.file_stem().unwrap().to_string_lossy();
        let svg_content = fs::read_to_string(&source_path)?;

        for i in 0..args.count {
            for (effect_name, template) in &effect_templates {
                let effect_id = format!("{}_{}", effect_name, i);
                let output_filename = format!("{}_{}_{}.png", source_name, effect_name, i);
                let output_path = args.out.join(&output_filename);

                let processed_svg = apply_effect(&svg_content, template, &effect_id)
                    .with_context(|| format!("Failed to apply effect '{}' to '{}' (variation {})", effect_name, source_name, i))?;
                
                render_svg(&processed_svg, &output_path, &font_db)
                    .with_context(|| format!("Failed to render SVG for '{}'", output_filename))?;

                println!("Generated: {:?}", output_path);
            }
        }
    }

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

fn apply_effect(svg_content: &str, effect_template: &str, effect_id: &str) -> Result<String> {
    let mut rng = rand::thread_rng();
    
    // プレースホルダの置換
    let mut effect_xml = effect_template.replace("{{ID}}", effect_id);
    
    // 簡易的なプレースホルダ置換 {{RANDOM_MIN_MAX}}
    while let Some(start) = effect_xml.find("{{RANDOM_") {
        if let Some(end) = effect_xml[start..].find("}}") {
            let placeholder = &effect_xml[start..start + end + 2];
            let parts: Vec<&str> = placeholder[9..placeholder.len() - 2].split('_').collect();
            if parts.len() == 2 {
                if let (Ok(min), Ok(max)) = (parts[0].parse::<f64>(), parts[1].parse::<f64>()) {
                    let val = rng.gen_range(min..max);
                    effect_xml = effect_xml.replace(placeholder, &val.to_string());
                    continue;
                }
            }
        }
        break; 
    }

    // roxmltreeでSVGを操作
    // 注意: roxmltreeは読み取り専用なので、文字列操作で属性を注入するか、
    // あるいは別のDOMライブラリを使う必要がありますが、SVGは構造がシンプルなので
    // ここでは文字列置換と挿入で対応します。
    
    let mut doc = svg_content.to_string();
    
    // <defs>タグの挿入（なければ追加）
    if !doc.contains("<defs>") {
        if let Some(pos) = doc.find("<svg") {
            if let Some(end_of_svg_tag) = doc[pos..].find(">") {
                doc.insert_str(pos + end_of_svg_tag + 1, "\n<defs>\n</defs>");
            }
        }
    }
    
    // defsにエフェクト定義を追加
    if let Some(pos) = doc.find("</defs>") {
        doc.insert_str(pos, &format!("{}\n", effect_xml));
    }

    // id="target" を探して filter="url(#effect-ID)" または transform="..." を追加
    // 非常に簡易的な実装
    let target_pattern = "id=\"target\"";
    if let Some(pos) = doc.find(target_pattern) {
        let insert_pos = pos + target_pattern.len();
        
        // テンプレートに <filter という文字列が含まれていればフィルターとして適用
        if effect_xml.contains("<filter") {
            doc.insert_str(insert_pos, &format!(" filter=\"url(#effect-{})\"", effect_id));
        }
        
        // テンプレートに <transform という独自タグが含まれていれば、その中身をtransform属性として適用
        if let Some(t_start) = effect_xml.find("<transform>") {
            if let Some(t_end) = effect_xml[t_start..].find("</transform>") {
                let transform_val = &effect_xml[t_start + 11..t_start + t_end];
                doc.insert_str(insert_pos, &format!(" transform=\"{}\"", transform_val.trim()));
            }
        }
    }

    Ok(doc)
}

fn render_svg(svg_content: &str, output_path: &Path, font_db: &usvg::fontdb::Database) -> Result<()> {
    let mut options = usvg::Options::default();
    options.fontdb = Arc::clone(&Arc::new(font_db.clone()));
    let rtree = usvg::Tree::from_str(svg_content, &options)?;

    let pixmap_size = rtree.size().to_int_size();
    let mut pixmap = tiny_skia::Pixmap::new(pixmap_size.width(), pixmap_size.height())
        .context("Failed to create pixmap")?;

    resvg::render(&rtree, tiny_skia::Transform::default(), &mut pixmap.as_mut());

    pixmap.save_png(output_path)?;
    Ok(())
}

# Image Variator

SVG画像に対して、ランダムなエフェクトや背景パターンを組み合わせて大量のバリエーション画像を自動生成するツールです。

## 概要

このプロジェクトは、`source` ディレクトリにあるSVGファイルをベースに、`effects` や `background` で定義されたテンプレートを適用し、指定された数だけ異なるバリエーションの画像を生成します。

生成には **Rust** を使用しており、高速な並列処理により大量の画像を効率よく作成できます。

## 開発環境

- **AI Assistant:** Junie
- **SVG Editor:** [BOXY SVG](https://boxy-svg.com/)
- **Language:** Rust

## 使い方

### 準備

1. `source/` にベースとなるSVGファイルを配置します。
    - SVG内の加工したい要素に `id="target"` を付与してください。
2. `effects/` に適用したいエフェクトのXML定義（フィルターやトランスフォーム）を配置します。
3. `background/` に背景パターンのXML定義を配置します。

### 実行

```bash
cargo run -- --count 5
```

オプション:
- `-s, --source`: ソースディレクトリ（デフォルト: `source`）
- `-e, --effects`: エフェクトディレクトリ（デフォルト: `effects`）
- `-b, --background`: 背景ディレクトリ（デフォルト: `background`）
- `-o, --out`: 出力ディレクトリ（デフォルト: `out`）
- `-c, --count`: 各ソース画像あたりの生成数（デフォルト: 5）

## ライセンス

このプロジェクトのコードおよび同梱されているリソースは、自由に使用・改変していただいて構いません。

---
*Created with the help of Junie.*

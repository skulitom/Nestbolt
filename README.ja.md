# Nestbolt

[English](https://github.com/skulitom/Nestbolt/blob/main/README.md) · [简体中文](https://github.com/skulitom/Nestbolt/blob/main/README.zh-CN.md) · 日本語

> このページは英語版 README の冒頭部分を要約した翻訳です。内容に違いがある場合は[英語版 README](https://github.com/skulitom/Nestbolt/blob/main/README.md) が優先されます。

Nestbolt は、**サイズの決まった板材**から切り出す人のための、無料でオープンソース（MIT）のネスティング（板取り）ツールです。対象はレーザーカッター、CNC ルーター、プラズマ、ウォータージェット、そして布や革の裁断です。材料の使用量ができるだけ少なくなるように部品を配置します。[ブラウザで動作し](https://skulitom.github.io/Nestbolt/)（ファイルは一切アップロードされません）、コマンドラインツールとしても、AI エージェントが呼び出せる MCP サーバーとしても使えます。

[ブラウザ版を開く](https://skulitom.github.io/Nestbolt/) ·
[リリースをダウンロード](https://github.com/skulitom/Nestbolt/releases) ·
[AI エージェントを接続する](https://github.com/skulitom/Nestbolt/blob/main/docs/AGENT_INTERFACE.md) ·
[ネスティングライブラリとして自分のプログラムに組み込む](https://github.com/skulitom/Nestbolt/blob/main/docs/EMBEDDING.md)（英語）

## 比較結果

凍結された v1 ベンチマークでは、同じ 60 秒の時間予算で、ジョブごとに Deepnest・SVGnest・Sparrow のうち最も良い結果と比べ、中央値で **8.5% 少ない材料**で済み、300 秒の予算では 9.6% 少なくなりました。これは最終ベンチマーク実行（新しいシード、調整に使っていない 10 件のジョブを含む）の結果です。60 秒の予算では、56 件中 8 件で Sparrow がまだ勝っています。

| 時間予算 | Nestbolt の有効なレイアウト | 最良の競合より少ない材料（中央値） | 勝ちまたは引き分け |
| --- | ---: | ---: | ---: |
| 60 秒 | 375/375 | **8.5%** | 56 件中 48 件 |
| 300 秒（長時間サブセット） | 60/60 | **9.6%** | 11 件中 11 件 |

最終受け入れ実行（2026-10-13）：凍結された 75 件の板材ジョブ（学術 35 件、メイカー 40 件。うち 10 件はどの調整にも使っていません）、各ツールで同じ時間予算と 1 CPU コア、ジョブごとに 5 つの新しいシードを使い、すべてのレイアウトを独立した検証器でチェックしました。詳しくは[英語版 README の比較セクション](https://github.com/skulitom/Nestbolt/blob/main/README.md#how-it-compares)と[すべての結果](https://skulitom.github.io/Nestbolt/results/)をご覧ください。

## 例

![451 個の文字の輪郭を 1 枚の板に配置。小さな文字が大きな文字の穴の中に入っている](docs/images/showcase.png)

1 CPU コアで 120 秒かけて、451 個の部品を 850 × 425 mm の板 1 枚に配置しました。4 サイズの DejaVu Sans Bold のグリフを、正確なベジェ輪郭、90° 回転、1 mm 間隔で使っています。29 文字が他の文字の穴の中に収まり、未使用の材料は上部にきれいな端材 1 つとして残ります。このレイアウトは独立した検証器を通過しています。

## バージョン

- [最新の安定版](https://github.com/skulitom/Nestbolt/releases/latest)をダウンロードしてください。[Windows アプリ](https://github.com/skulitom/Nestbolt/releases/latest/download/nestbolt-app-windows-x64.zip) は ZIP を展開して `nestbolt-app.exe` を開きます。ネットに接続していないパソコンでも、[単体の HTML ファイル](https://github.com/skulitom/Nestbolt/releases/latest/download/nestbolt-app.html) をコピーしてブラウザで使えます。フォルダー内の DXF を一括で開き、ファイル名と番号で部品を探して拡大し、選んだ部品だけを回転できます。仕分け用に部品の位置を示す図も印刷できます。部品を選択せずにマウスホイールで拡大し、**Pan** で表示範囲を移動できます。
- **Check sheet files** では、USB メモリ内の切断用 ZIP または DXF フォルダーを開いているジョブと照合できます。CSV の読み込みや表計算ソフトからの貼り付けで注文を取り込み、部品ごとの残数を確認して切断リストを印刷できます。[注文の手順](docs/ORDERS.md)（英語）もご覧ください。LightBurn プロジェクトのネスティングは引き続きプレビュー機能です。
- **[v0.7.0](https://github.com/skulitom/Nestbolt/releases/tag/v0.7.0)**（2026-12-31）では、長いテーパー形状の部品や L 字形の部品を向かい合わせや段違いに並べ、v0.6.4 より少ない板に収められる場合があります。ブラウザ版では、部品を置けない位置に動かしても板の表示位置がずれません。切り抜かれてしまう彫刻用の枠があれば、アプリが確認します。`DOS932`、`GB2312`、`BIG5`、`KSC5601` の文字コードを指定した古い DXF も開けます。
- **[v0.6.4](https://github.com/skulitom/Nestbolt/releases/tag/v0.6.4)**（2026-12-29）から、ズームやパンを行うと数値入力欄からフォーカスが外れます。幅 1500 mm の板で左右に 10 mm ずつ余白を取った場合も、幅 1479.95 mm のパネルを配置できます。低速のパソコンでは、**Repeatable** を有効にして **Wait up to** を延ばすと、同じ探索にさらに時間をかけられます。
- [v0.6.3](https://github.com/skulitom/Nestbolt/releases/tag/v0.6.3)（2026-12-29）、[v0.6.2](https://github.com/skulitom/Nestbolt/releases/tag/v0.6.2)（2026-12-29）、[v0.6.1](https://github.com/skulitom/Nestbolt/releases/tag/v0.6.1)（2026-12-28）、[v0.6.0](https://github.com/skulitom/Nestbolt/releases/tag/v0.6.0)（2026-12-28）、[v0.5.0](https://github.com/skulitom/Nestbolt/releases/tag/v0.5.0)（2026-12-22）、[v0.4.0](https://github.com/skulitom/Nestbolt/releases/tag/v0.4.0)（2026-12-17）、[v0.3.0](https://github.com/skulitom/Nestbolt/releases/tag/v0.3.0)（2026-12-11）、[v0.2.0](https://github.com/skulitom/Nestbolt/releases/tag/v0.2.0)（2026-11-28）と v0.1.0 も引き続きダウンロードできます。ホストされているブラウザ版は `main` から手動でデプロイされます。
- v0.6.2 で `degenerate contour skipped` と表示されたら、切断前に出力ファイルの穴を元の図面と照合してください。数量が合っていても、輪郭が自己交差する穴が抜け落ちることがあります。
- v0.2.0 で AutoCAD 2007 形式の DXF 出力を修正しました。挿入したブロック内でも、平面上の 3D ポリラインをワールド座標で読み取ります。ペーパー空間のブロック参照はスキップされ、表題欄の図形が部品リストに混入するのを防ぎます。
- 共通線カットは既定で穴を空けておきます。穴の中への配置と共通線の探索を両方有効にした開発用13件の比較では、切断距離の削減率の中央値はカーフ幅0.2 mmで13.031%、1.5 mmで13.101%でした。両方のカーフ幅で、全ジョブの材料使用量は通常の配置に対して+1%以内でした。[ジョブ別の結果](benchmarks/results/h5-rigid-host-rows-20261120.md)。共有部分を二度切らないよう、CAM で準備してください。v0.4.0 からは、カーフをすでに含む図面に **Drawn lines are tool paths** または `--common-line --tool-paths` を使えます。この場合、書き出しでは検出した共有辺を CUT から除きます。[ツールパスの制限](docs/COMMON_LINES.md#lines-that-already-include-the-kerf)。
- `nestbolt completions <shell>` は bash、zsh、fish、elvish、PowerShell 用の補完スクリプトを出力します（例：`nestbolt completions fish > ~/.config/fish/completions/nestbolt.fish`）。v0.4.0 より前のリリースにはありません。
- **[v0.2.0-alpha.1 プレビュー](https://github.com/skulitom/Nestbolt/releases/tag/v0.2.0-alpha.1)**：編集可能な LightBurn プロジェクトのネスティング（**プレビュー機能**）、リードイン用の余白、大きな曲線図面の改善を含みます。Windows x64、Linux x64、macOS Apple シリコン向けのツールと、Windows 用 MCP バンドルがあります。インポートの受け入れ検証は継続中で、v1.1 計画は 75% 完了しています。上のベンチマークの数値は凍結された `75cbb32` ビルドのもので、このプレビューでは競合ツールとの新しい比較は行っていません。

## AI エージェントでの利用

MCP サーバー `nestbolt-mcp` には `import_parts`、`nest`、`validate_layout`、`export_layout`、`estimate_sheets`、`export_offcut`、`quote_layout` の 7 つのツールがあります。ネットワーク、アカウント、認証情報は不要です。すべてのパスはワークスペース内にある必要があり、ファイルを上書きすることはありません。`estimate_sheets` は下限を示すだけで、レイアウトではありません。Nestbolt は機械の安全性や適合性を保証しません。

Claude Code ではプラグインもインストールできます（先に 最新のリリースに含まれる `nestbolt-mcp` を PATH に置いてください）：

```text
/plugin marketplace add https://raw.githubusercontent.com/skulitom/Nestbolt/main/.claude-plugin/marketplace.json
/plugin install nestbolt@nestbolt
```

詳しくは[エージェントインターフェースのドキュメント](https://github.com/skulitom/Nestbolt/blob/main/docs/AGENT_INTERFACE.md)（英語）をご覧ください。

## ライセンス

Nestbolt は [MIT](https://github.com/skulitom/Nestbolt/blob/main/LICENSE) ライセンスです。jagua-rs は改変していない MPL-2.0 の依存関係で、`crates/core/src/separate.rs` のセパレーターは Sparrow（MIT）から派生したものです。

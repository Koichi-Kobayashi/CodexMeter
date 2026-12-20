# Codex Meter

[English](README.md) · **日本語**

Windows 11 x64 用の常駐ウィジェットです。ローカルの Codex セッション履歴から、利用枠の残量、リセット時刻、トークンとキャッシュの使用状況を表示します。外部 API や認証ファイルは使いません。

![通常モード](docs/images/normal.png)

![コンパクトモード](docs/images/compact.png)

画像はテスト用の合成ログを読み込んだものです。

## 起動

配布用の `CodexMeter.exe` を任意のローカルフォルダーに置いて実行します。初回はウィジェットを表示してからバックグラウンドで履歴を取り込みます。多重起動時は既存のウィンドウを表示します。

| 操作 | 結果 |
|---|---|
| 上部の余白をドラッグ | 移動。作業領域の端に近付けて離すと吸着 |
| 右上の斜め矢印 | 通常とコンパクトの切り替え。位置はモード別に保存 |
| 歯車 | 言語、テーマ、表示、常駐動作、通知、ログの場所などを変更して保存 |
| ピン | コンパクトで最前面を切り替え |
| リング、グラフ、カード、コンパクトのデータ行 | 詳細ウィンドウを開く |
| グラフにマウスを置く | 対応する値を表示 |
| 右下の更新 | ファイルの位置と追記を再確認 |
| トレイの左クリック / 右クリック | 表示切り替え / メニュー。クリックスルー解除、位置リセット、終了もここから |

**設定 → ウィジェットの数値** で、カンマ区切り（`1,234,567`）と省略表示（`1.23M`）を切り替えられます。初回はカンマ区切りです。更新時は保存済みの設定を引き継ぎます。詳細画面とグラフのツールチップはどちらの設定でもカンマ区切りです。

既定では閉じてもトレイに残ります。完全終了はトレイの「終了」を使ってください。自動起動は既定でオフです。オンにすると現在の EXE のパスをユーザー別の Windows Run キーに登録します。ファイルを移動・削除する前にオフにしてください。

## ビルド方法

1. Windows 11 x64 に Visual Studio Build Tools の「C++ によるデスクトップ開発」をインストールします。MSVC x64、Windows SDK（rc.exe を含む）が必要です。
2. [rustup](https://rustup.rs/) をインストールし、新しい PowerShell を開きます。Rust 1.100.1、Edition 2024 を使用します。初回はツールチェーンと依存ライブラリの取得に通信が必要です。
3. Cargo.toml のあるフォルダーから実行します。

```powershell
Set-Location C:\Users\kobayashi\source\repos\CodexMeter
rustup toolchain install 1.100.1-x86_64-pc-windows-msvc --profile minimal --component rustfmt --component clippy
cargo build --release --locked
.\target\release\codex-meter.exe
```

出力先は通常 `target\release\codex-meter.exe` です。CARGO_TARGET_DIR が指定済みの場合はその配下の release に出力されます。Slint の UI、アイコンと SQLite はビルド時に組み込みます。開発中の起動は `cargo run` です。既存の常駐版を終了してから起動してください。

### 品質確認

```powershell
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test
cargo build --release
```

テストは一時ディレクトリ内の合成データで実行します。Cargo.lock をバージョン管理に含めてください。

## ログと保存場所

- 「Codex ホーム」には sessions を含む親フォルダーを指定します。空欄では CODEX_HOME、続いて %USERPROFILE%\.codex を使います。
- アプリの設定は %LOCALAPPDATA%\CodexMeter\settings.toml、インデックスは同じ場所の meter-*.sqlite です。CODEX_METER_DATA で分離できます。DB にはプロジェクトパスやセッション ID が入るため共有しないでください。
- 再構築するには、トレイから完全終了し、該当する SQLite ファイルと付随する -wal / -shm を別の場所へ退避してから再起動します。ローカルログを変更する必要はありません。削除済みの元ログの情報や通知済みの記録は再構築されません。
- 日本語・英語に対応。初期言語は Windows の表示言語が日本語なら日本語、それ以外は英語。時刻と集計の境界はローカル時間です。任意期間は YYYY-MM-DD で指定し、両端の日を含みます。
- 最新イベントと同じ作者区分の記録のみ表示します。認証中のアカウントは確認しません。識別できない場合は最新スレッドだけに限定します。ログにない ChatGPT の内訳は表示できません。
- 5時間枠・週間枠は残量です。15分より古い観測値やリセット予定を過ぎた値は更新待ちです。利用枠の推定回復は行いません。LIVE は両枠の記録が有効なことを示します。利用枠の消費率とトークン数は独立しています。

[ログ仕様](docs/log-format.md) ・ [設計と制約](docs/architecture.md) ・ [測定結果](docs/performance.md)

## ライセンス

Codex Meter のソースコードには [MIT ライセンス](LICENSE) が適用されます。

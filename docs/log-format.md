# ローカルログの調査記録

2026-12-20、Windows 11 x64、実装開始前の観察。認証ファイルは対象外。個人情報・実際の会話・絶対パス・モデル値・利用率は例示していない。

## 探索範囲

この環境は CODEX_HOME 未設定。既定の %USERPROFILE%\.codex にある config.toml のトップレベルで model と model_reasoning_effort のキーを確認。これは既定設定であり過去の使用実績ではないので、アプリは設定ファイルを解析しない。初回の走査対象は sessions 以下の rollout-*.jsonl 41本、約110 MB。archived_sessions は空で、移動については合成ログで試験した。調査中もファイルが増えたため件数は観察時点ごとに異なる。

アプリは設定画面の絶対パス、環境変数 CODEX_HOME、既定パスの順でルートを選び、直下の sessions と archived_sessions 以下の JSONL だけを読む。

| 種類 | 実際に確認した階層 | 取り扱い |
|---|---|---|
| 共通 | timestamp / type / payload / ordinal | timestamp は RFC3339。UTC のマイクロ秒で記録。ordinal は集計に使わない |
| session_meta | payload.id、session_id、cwd、creator_account_id、creator_user_id、parent_thread_id、history_base | スレッドは id、セッション数は session_id を優先。親と子で id と session_id の対応が異なる |
| turn_context | payload.model、effort、cwd | 推論レベルは実測では effort。reasoning_effort も読み取り可能。未記録なら不明 |
| event_msg | payload.type = token_count | 外側の type だけでは判定できない。info と rate_limits は独立に読む |
| 使用量 | payload.info.total_token_usage / last_token_usage | input_tokens、cached_input_tokens、output_tokens、reasoning_output_tokens、total_tokens。cache_write_input_tokens も存在するが加算しない |
| 利用枠 | payload.rate_limits.limit_id / primary / secondary | 各枠の used_percent、window_minutes、resets_at。リセット予定は Unix 秒。履歴のキーに種類と期間を含める |

## 集計規則と根拠

最初のイベント調査で token_count 4,383件。4,376件で codex、300分と10,080分の組、ほか7件は premium で両期間なし。info の累計なしが3件。累計が変わらないイベントを19件、直前との差分合計が last と一致するものを4,333件確認した。compacted も8件あった。最初の累計と last が異なるスレッドが1件あり、最初の累計をそのまま現在の期間へ加算しない。

- 初回は last を優先。累計だけならその値を初期分とする。以降は各フィールドの累計差分を使い、同一累計をスキップ。カウンター減少時は妥当な last のみ。last しかない行では前回累計があればその分だけ進める。モデル変更・圧縮イベント自体では累計をリセットしない。
- 実測では合計は入力＋出力で、キャッシュは入力以下、推論は出力以下。合計は記録済み total_tokens のみを合算。非キャッシュは入力−キャッシュ、ヒット率は集計後のキャッシュ÷入力。入力ゼロは「—」。
- 後続調査では42ファイルに対し session_id は17種類。イベントの一意性はアカウント区分・スレッド・UTC時刻で判定。複製やアーカイブ再読込は一意制約で除外する。同じスレッドの同じマイクロ秒に複数の異なる使用イベントが存在すると過少集計になる。別スレッドとして再記録された継承履歴を完全に復元することはできない。
- 作者のアカウントとユーザーの組をローカルの64ビットハッシュで区別。識別子の原文は保存しない。作者が不明ならスレッド単位に隔離。直近イベントと同じ区分を表示する。認証中のアカウント確認、同じスレッド内でのアカウント交代、ChatGPT 側の消費内訳や請求金額は取得不可。
- 枠は codex かつ期間が一致した行を採用。primary / secondary の順は不問。他の識別子や期間から推定しない。欠落時は取得不可。15分を超えた記録、未来の取得時刻、リセット予定不明・経過済みは更新待ち。15分はアプリ独自の鮮度基準。詳細には最終観測値と時刻を残す。新しい予定時刻と使用率低下、旧予定時刻の経過を確認してからリセット通知を出す。
- 端末に記録されていない利用、欠落行の内訳、別端末のトークン、料金プラン上の正式な残量は復元できない。入力項目が不足する形式は推測せず使用量を除外する。

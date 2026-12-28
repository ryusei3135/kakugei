# 開発ドキュメント

すべてのコードは `src/main.rs` にあります。

## 全体構成

| 型・関数 | 役割 |
|---|---|
| `Move` / `MoveData` | 技の種類と性能 |
| `AnimState` | キャラクターの状態 |
| `FighterTextures` | 画像の読み込み。1P と 2P で共有 |
| `Input` | 1 フレーム分の操作。キーボードと CPU で共通 |
| `Keyboard` | キー入力と 2 回押しの判定 |
| `Ai` / `AiAction` | CPU の思考 |
| `Fighter` | 移動、技、当たり判定、被弾、描画 |
| `GameState` | `Title` → `Countdown` → `Playing` → `Ko` → `Countdown`（トレーニングは `Countdown` なし） |
| `DamagePopup` | 受けたダメージの数字（0.8 秒表示） |
| `draw_gauge` | ゲージの描画 |
| `mp3_to_wav` / `load_mp3` | mp3 を WAV に変換して読み込む |

## 1 フレームの流れ

1. F1、Esc、`GameState` を処理する。トレーニング中は 2P の入力を常に空にする。
2. 1P・2P の `Input` を作る。対戦前は空の入力にする。
3. 両者を `update` する。
4. 技を出した側がいれば効果音を鳴らす。
5. 当たり判定を処理する。
6. 背景、キャラクター、UI を描画する。

## 状態（AnimState）

| 状態 | 内容 |
|---|---|
| `Idle` / `Walk` | 待機、移動（移動速度 250 px/秒） |
| `Attack(Move)` | 技の実行中。他の操作は不可 |
| `Dash` | 突進。最大 0.3 秒、相手との間隔が 70px になると終了 |
| `Dodge` | 回避。0.3 秒後退する。再使用まで開始から 0.7 秒 |
| `Guard` | ガード。相手が 200px 以内で攻撃中に後ろを押すと入る |
| `Hit` | 被弾硬直。打撃 0.35 秒、投げ 0.7 秒 |

ジャンプの初速は -550、重力は 1400 です。地面は画面の高さの 75% の位置です。

## 技の性能

すべての技は 4 コマです。

| 技 | 1コマ(秒) | 全体(秒) | 判定開始(秒) | リーチ | 踏み込み(px/秒) | ダメージ | 精神力 |
|---|---|---|---|---|---|---|---|
| Punch | 0.07 | 0.28 | 0.07 | 65 | 0 | 8 | 6 |
| Kick | 0.09 | 0.36 | 0.18 | 75 | 0 | 12 | 8 |
| Osoto | 0.11 | 0.44 | 0.22 | 75 | 120 | 18 | 12 |
| Ogoshi | 0.11 | 0.44 | 0.22 | 40 | 60 | 18 | 12 |
| Seoi | 0.13 | 0.52 | 0.26 | 42 | 0 | 22 | 14 |
| TokonOsoto | 0.14 | 0.56 | 0.28 | 60 | 追尾 | 36 | 0 |
| TokonOgoshi | 0.14 | 0.56 | 0.28 | 60 | 追尾 | 40 | 0 |

- 判定は 3 コマ目に出ます。`Punch` だけは 2～3 コマ目です。
- 闘魂必殺は最初の 2 コマの間、`RUSH_SPEED`（3000 px/秒）で相手を追いかけます。`data()` 内の踏み込み値は使っていません。

## 当たり判定

- `Kick` は足元（上端 +80px、高さ 45px）です。`Osoto` はリーチ 75、上端 -10px、高さ 125px です。
- 食らい判定は、128×128 のキャラクター枠の左右を 24px、上を 10px 縮めた矩形です。
- 闘魂必殺の攻撃判定は上に 150px 広く、ジャンプでは避けられません。
- 両者の判定を先に調べてから適用するため、処理順で 1P が有利になることはありません。
- `attack_has_hit` により、1 回の技は 1 回だけ当たります。

`take_hit` は次の順に判定します。

1. 回避中: 無効化（その技は終了扱い）。回避の次に、無敵中（`invincible_timer`）なら通常技は当たらない
2. 突進中で通常技: すり抜ける
3. 通常の投げ技で相手が空中: 当たらない
4. ガード中で通常技: 無効化し、15px 押し戻す
5. 自分が闘魂必殺中: スタミナだけ減り、技は継続
6. それ以外: 被弾。打撃は 30px、投げは 80px 後退し、投げは打ち上げる

## KO

`apply_damage` は、スタミナが 0 の状態でダメージを受けると `knocked_out` を立てます。0 になった直後は `exhausted_timer` の間、回復が止まります。KO 演出はズーム（1.2 秒）、暗転（1 秒）、勝利数の表示（1.2 秒）の順で、ズームは `Camera2D` を使います。相打ちは勝利数に加算しません。

## CPU（Ai）

| 定数 | 値 | 意味 |
|---|---|---|
| `DODGE_CHANCE` | 0.2 | 相手の攻撃を回避する確率 |
| `GUARD_CHANCE` | 0.3 | 相手の攻撃をガードする確率 |
| `ATTACK_RANGE` | 100 | 攻撃を選ぶ距離 |

0.2～0.45 秒ごとに行動を選び直します。遠ければ接近（ときどき突進）、近ければ打撃、投げ、後退、待機から選びます。闘魂状態で距離が 220px 未満なら必殺技を狙います。

## 画像と音声

| ファイル | 用途 |
|---|---|
| `01_idle_1`, `02_idle_2` | 待機 |
| `04_walk_1`, `05_walk_2` | 移動 |
| `02_punch_kumite_frame_01～04` | 殴り |
| `01_kick_sweep_frame_01～04` | 蹴り |
| `03_rush_osotogari_frame_01～04` | 大外、突進（1 コマ目） |
| `04_rush_ogoshi_frame_01～04` | 大腰、背負投、回避（1 コマ目） |
| `06_tokon_ouchigari_frame_01～04` | 闘魂 突進大外 |
| `05_tokon_ogoshi_frame_01～04` | 闘魂 突進大腰 |
| `hit_pose_1` / `hit_pose_2` | ガード / 被弾 |
| `bg`, `gauge` | 背景、ゲージ枠 |
| `pause_title`, `pause_home`, `pause_retry` | 一時停止画面の文字 |
| `punch_mp3_1.mp3`, `punch_mp3_2.mp3` | 技を出すときの音（ランダム） |

画像はすべて PNG で、右向きを基準にしています。左向きは反転して描画します。技の画像は 0.54 倍、下の余白を 8px として描画します。`gauge.png` を差し替える場合は `GAUGE_FRAME` と `GAUGE_INNER` も調整してください。

macroquad は mp3 を再生できないため、起動時に symphonia で 16bit ステレオの WAV に変換しています。

## 調整用の定数

`INVINCIBLE_SECONDS`、`HITS_FOR_INVINCIBLE`、`GUARD_DISTANCE`、`EXHAUSTED_SECONDS`、`KO_ZOOM_SECONDS`、`KO_DARK_SECONDS`、`KO_SCORE_SECONDS`、`KO_ZOOM`、`BASE_G`、`BASE_K`、`POPUP_SECONDS`、`STAMINA_MAX`、`STAMINA_RECOVERY`、`SPIRIT_MAX`、`PINCH_STAMINA`、`PINCH_SPIRIT`、`RUSH_SPEED`、`RUSH_STOP`、`COUNTDOWN_SECONDS`、`Keyboard::DOUBLE_TAP`、`Ai` の定数、`Move::data()`

## 技を追加する手順

1. `Move` に項目を追加し、`data()` に性能を書く。
2. `FighterTextures` に画像を追加する。
3. `choose_move` にコマンドを追加する。
4. `draw` で画像を対応づける。
5. 必要なら `Ai` の行動にも追加する。

## 未実装・制限

- ○本先取などの試合終了
- 背負投の専用画像
- 日本語フォント（画面の文字は英語）
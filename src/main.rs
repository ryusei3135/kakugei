use macroquad::audio::{load_sound_from_bytes, play_sound, PlaySoundParams, Sound};
use macroquad::prelude::*;
use macroquad::rand;
use symphonia::core::audio::SampleBuffer;
use symphonia::core::errors::Error as AudioError;
use symphonia::core::io::MediaSourceStream;

#[derive(PartialEq, Clone, Copy)]
enum Move {
    Punch,       // G      殴り
    Kick,        // K      蹴り
    Osoto,       // →K     大外
    Ogoshi,      // ←K     大腰
    Seoi,        // ←G     背負投
    TokonOsoto,  // →→+→K  闘魂必殺
    TokonOgoshi, // →→+←K  闘魂必殺
}

// 技の性能
struct MoveData {
    frame_time: f32, // 1コマの秒数
    reach: f32,
    damage: f32,
    spirit: f32,  // 技を出したときに増える精神力
    lunge: f32,   // 当たるまで前に進む速さ
    throw: bool,  // 投げ技（ガード不可・地上の相手のみ・打ち上げる）
}

const CHAR_SCALE: f32 = 1.5; // キャラの大きさ（1.0が元のサイズ）

// 突進と、闘魂必殺の踏み込みの速さ（60fpsで1フレーム50px）
const RUSH_SPEED: f32 = 3000.0;
const RUSH_STOP: f32 = 70.0 * CHAR_SCALE; // 相手との間隔がここまで来たら止まる

// 基礎ダメージ（G と K）。各技のダメージは「基礎ダメージ × 技の倍率」
const BASE_G: f32 = 8.0;
const BASE_K: f32 = 12.0;

impl Move {
    // 闘魂必殺は回避以外では防げない
    fn is_tokon(self) -> bool {
        matches!(self, Move::TokonOsoto | Move::TokonOgoshi)
    }

    fn data(self) -> MoveData {
        let (frame_time, reach, damage, spirit, lunge, throw) = match self {
            Move::Punch => (0.07, 65.0, BASE_G, 6.0, 0.0, false),
            Move::Kick => (0.09, 75.0, BASE_K, 8.0, 0.0, false),
            Move::Osoto => (0.11, 75.0, BASE_K * 1.5, 12.0, 120.0, true),
            Move::Ogoshi => (0.11, 40.0, BASE_K * 1.5, 12.0, 60.0, true),
            Move::Seoi => (0.13, 40.0, BASE_G * 2.75, 14.0, 0.0, true),
            Move::TokonOsoto => (0.14, 60.0, BASE_K * 3.0, 0.0, 450.0, true),
            Move::TokonOgoshi => (0.14, 60.0, BASE_K * 3.5, 0.0, 350.0, true),
        };
        MoveData { frame_time, reach, damage, spirit, lunge, throw }
    }
}

#[derive(PartialEq, Clone, Copy)]
enum AnimState {
    Idle,
    Walk,
    Attack(Move),
    Dash,  // →→ 突進
    Dodge, // ↓ 回避
    Guard, // Shiftで防御（hit_pose_1）
    Hit,   // 攻撃を食らった状態（hit_pose_2）
}

// 画像の表示倍率（待機画像の高さ340pxが画面上で150px × CHAR_SCALE になる）
const SPRITE_SCALE: f32 = 150.0 / 340.0 * CHAR_SCALE;
// 元画像ごとの描かれている大きさの差を直す倍率
const HIT_SCALE: f32 = 0.58;
const THROW_SCALE: f32 = 0.82;

// 1枚の画像と、その描き方
struct Sprite {
    tex: Texture2D,
    anchor: f32, // キャラの中心のX座標（元画像のピクセル、右向き）
    foot: f32,   // 足元より下の余白（元画像のピクセル）
    scale: f32,
}

// 共通のテクスチャセット（1Pと2Pで同じ画像を共有してメモリ節約）
struct FighterTextures {
    idle: Vec<Sprite>,
    punch: Vec<Sprite>,
    kick: Vec<Sprite>,
    osoto: Vec<Sprite>,  // 投げ技の画像は相手も一緒に描かれている
    ogoshi: Vec<Sprite>,
    seoi: Vec<Sprite>,
    hit: Vec<Sprite>, // HitPose の順
}

async fn load_image(name: &str) -> Texture2D {
    let tex = load_texture(&format!("assets/{}.png", name)).await.unwrap();
    tex.set_filter(FilterMode::Nearest);
    tex
}

// (ファイル名, 中心X, 下の余白) の一覧を読み込む
async fn load_sprites(list: &[(&str, f32, f32)], scale: f32) -> Vec<Sprite> {
    let mut sprites = Vec::new();
    for &(name, anchor, foot) in list {
        sprites.push(Sprite { tex: load_image(name).await, anchor, foot, scale: SPRITE_SCALE * scale });
    }
    sprites
}

impl FighterTextures {
    async fn load() -> Self {
        Self {
            idle: load_sprites(&[("01_idle_1", 140.0, 0.0), ("02_idle_2", 141.0, 0.0)], 1.0).await,
            punch: load_sprites(&[
                ("07_punch_1", 140.0, 0.0),
                ("08_punch_2", 143.0, 0.0),
                ("09_punch_3", 145.0, 0.0),
                ("10_punch_4", 140.0, 0.0),
            ], 1.0).await,
            kick: load_sprites(&[
                ("03_kick_1", 135.0, 0.0),
                ("04_kick_2", 140.0, 0.0),
                ("05_kick_3", 130.0, 0.0),
                ("06_kick_4", 148.0, 0.0),
            ], 1.0).await,
            osoto: load_sprites(&[
                ("osoto_gari_4_frames/01_grip_and_balance", 150.0, 0.0),
                ("osoto_gari_4_frames/02_sweep_entry", 160.0, 0.0),
                ("osoto_gari_4_frames/03_opponent_airborne", 150.0, 0.0),
                ("osoto_gari_4_frames/04_takedown", 130.0, 23.0),
            ], THROW_SCALE).await,
            ogoshi: load_sprites(&[
                ("attacker/attacker_frame_1", 390.0, 1.0),
                ("attacker/attacker_frame_2", 300.0, 0.0),
                ("attacker/attacker_frame_3", 380.0, 0.0),
                ("attacker/attacker_frame_4", 200.0, 0.0),
            ], THROW_SCALE).await,
            seoi: load_sprites(&[
                ("seoi_nage_4_frames/01_grip_and_entry", 380.0, 0.0),
                ("seoi_nage_4_frames/02_turn_and_load", 260.0, 0.0),
                ("seoi_nage_4_frames/03_shoulder_throw", 390.0, 0.0),
                ("seoi_nage_4_frames/04_landing", 210.0, 22.0),
            ], THROW_SCALE).await,
            hit: load_sprites(&[
                ("01_hit_light_recoil", 200.0, 0.0),
                ("02_hit_body_recoil", 245.0, 0.0),
                ("03_hit_airborne", 240.0, 0.0),
                ("04_hit_fall_recovery", 230.0, 0.0),
            ], HIT_SCALE).await,
        }
    }
}

// 食らったときの画像
#[derive(Clone, Copy)]
enum HitPose {
    Light,    // 殴られた
    Body,     // 蹴られた
    Airborne, // 闘魂必殺以外で空中にいるときに打撃を受けた
    Down,     // 投げられた後
}

const THROW_DISTANCE: f32 = 80.0 * CHAR_SCALE; // 投げた相手が落ちる位置
const DOWN_SECONDS: f32 = 0.5; // 投げの後に倒れている時間

// 投げ終わったら、隠していた相手を投げた先に出す
fn finish_throw(thrower: &Fighter, victim: &mut Fighter) {
    victim.x = (thrower.x + THROW_DISTANCE * thrower.direction()).clamp(0.0, screen_width() - victim.width);
    victim.facing_left = !thrower.facing_left;
}

const SPIRIT_MAX: f32 = 100.0; // 満タンで闘魂状態
const PINCH_STAMINA: f32 = 35.0; // これ以下はピンチ
const PINCH_SPIRIT: f32 = 6.0; // ピンチ中に1秒で増える精神力

// 1フレーム分の操作入力（forward/back は自分の向きが基準）
#[derive(Default, Clone, Copy)]
struct Input {
    forward: bool,
    back: bool,
    dash: bool,  // →→
    dodge: bool, // ↓
    jump: bool,
    punch: bool,
    kick: bool,
}

// 方向キーの2回押しを判定する
#[derive(Default)]
struct Keyboard {
    last_forward: Option<bool>,
    since_tap: f32,
}

impl Keyboard {
    const DOUBLE_TAP: f32 = 0.25;

    // 1P = ←→↑ / G / K / ↓、2P = A D W / F / R / S
    fn read(&mut self, dt: f32, is_player1: bool, facing_left: bool) -> Input {
        let [left, right, jump, dodge, punch, kick] = if is_player1 {
            [KeyCode::Left, KeyCode::Right, KeyCode::Up, KeyCode::Down, KeyCode::G, KeyCode::K]
        } else {
            [KeyCode::A, KeyCode::D, KeyCode::W, KeyCode::S, KeyCode::F, KeyCode::R]
        };
        let (fwd, back) = if facing_left { (left, right) } else { (right, left) };
        let mut input = Input {
            forward: is_key_down(fwd),
            back: is_key_down(back),
            jump: is_key_pressed(jump),
            dodge: is_key_pressed(dodge),
            punch: is_key_pressed(punch),
            kick: is_key_pressed(kick),
            ..Default::default()
        };

        self.since_tap += dt;
        for (key, is_forward) in [(fwd, true), (back, false)] {
            if is_key_pressed(key) {
                if self.last_forward == Some(is_forward) && self.since_tap <= Self::DOUBLE_TAP {
                    input.dash = is_forward;
                    self.last_forward = None;
                } else {
                    self.last_forward = Some(is_forward);
                    self.since_tap = 0.0;
                }
            }
        }
        input
    }
}

#[derive(Clone, Copy)]
enum AiAction {
    Wait,
    Approach,
    Retreat,
    Attack(Move),
    Special,
}

// CPUの思考
struct Ai {
    action: AiAction,
    think_timer: f32,
    guard_timer: f32,
    saw_opponent_attack: bool,
}

impl Ai {
    // 強さの調整用
    const GUARD_CHANCE: f32 = 0.3;
    const DODGE_CHANCE: f32 = 0.2;
    const ATTACK_RANGE: f32 = 100.0 * CHAR_SCALE;

    fn new() -> Self {
        Self {
            action: AiAction::Wait,
            think_timer: 0.0,
            guard_timer: 0.0,
            saw_opponent_attack: false,
        }
    }

    fn think(&mut self, dt: f32, me: &Fighter, opponent: &Fighter) -> Input {
        let mut input = Input::default();
        let distance = (opponent.x - me.x).abs();
        self.think_timer -= dt;
        self.guard_timer -= dt;

        if !opponent.is_attacking() {
            self.saw_opponent_attack = false;
        } else if !self.saw_opponent_attack && distance < Self::ATTACK_RANGE + 50.0 {
            self.saw_opponent_attack = true;
            let roll = rand::gen_range(0.0, 1.0);
            if roll < Self::DODGE_CHANCE {
                input.dodge = true;
                return input;
            } else if roll < Self::DODGE_CHANCE + Self::GUARD_CHANCE {
                self.guard_timer = 0.35;
            }
        }

        if me.state == AnimState::Hit || me.is_attacking() {
            return input;
        }
        if self.guard_timer > 0.0 {
            input.back = true; // 後ろを押すとガード
            return input;
        }

        if self.think_timer <= 0.0 {
            self.think_timer = rand::gen_range(0.2, 0.45);
            let roll: f32 = rand::gen_range(0.0, 1.0);
            self.action = if me.is_tokon() && distance < 220.0 * CHAR_SCALE {
                input.dash = true;
                AiAction::Special
            } else if distance > Self::ATTACK_RANGE {
                if distance > 250.0 * CHAR_SCALE && roll < 0.2 {
                    input.dash = true;
                }
                if roll < 0.8 { AiAction::Approach } else { AiAction::Wait }
            } else {
                match (roll * 8.0) as u32 {
                    0 | 1 => AiAction::Attack(Move::Punch),
                    2 => AiAction::Attack(Move::Kick),
                    3 => AiAction::Attack(Move::Osoto),
                    4 => AiAction::Attack(Move::Ogoshi),
                    5 => AiAction::Attack(Move::Seoi),
                    6 => AiAction::Retreat,
                    _ => AiAction::Wait,
                }
            };
        }

        match self.action {
            AiAction::Wait => {}
            AiAction::Approach => input.forward = distance > Self::ATTACK_RANGE - 30.0,
            AiAction::Retreat => input.back = true,
            AiAction::Attack(mv) => {
                input.punch = matches!(mv, Move::Punch | Move::Seoi);
                input.kick = !input.punch;
                input.forward = mv == Move::Osoto;
                input.back = matches!(mv, Move::Ogoshi | Move::Seoi);
                self.action = AiAction::Wait;
            }
            AiAction::Special => {
                // 突進した次のフレーム以降に K を入力する
                if me.dash_window > 0.0 && !input.dash {
                    input.kick = true;
                    input.forward = rand::gen_range(0.0, 1.0) < 0.5;
                    input.back = !input.forward;
                    self.action = AiAction::Wait;
                }
            }
        }
        input
    }
}

// スタミナの調整用
const STAMINA_MAX: f32 = 100.0;
const STAMINA_RECOVERY: f32 = 4.0; // 1秒あたりの回復量
const INVINCIBLE_SECONDS: f32 = 1.0; // 無敵時間
const HITS_FOR_INVINCIBLE: u32 = 5; // パンチ・キックを合わせてこの回数受けると無敵
const GUARD_DISTANCE: f32 = 200.0 * CHAR_SCALE; // この距離以内の攻撃をガードする
const EXHAUSTED_SECONDS: f32 = 3.0; // 0になったあと回復が止まる時間（この間に受けると負け）

// gauge.png 内の位置（画像のピクセル単位）
const GAUGE_FRAME: Rect = Rect { x: 77.0, y: 215.0, w: 2018.0, h: 255.0 }; // 余白を除いた枠全体
const GAUGE_INNER: Rect = Rect { x: 160.0, y: 265.0, w: 1853.0, h: 151.0 }; // 中身を塗る範囲

// スタミナゲージを描画する。from_right が true なら右端を基準に残量を表示
fn draw_gauge(frame: &Texture2D, x: f32, y: f32, width: f32, ratio: f32, from_right: bool, color: Color) {
    let scale = width / GAUGE_FRAME.w;
    let inner_x = x + (GAUGE_INNER.x - GAUGE_FRAME.x) * scale;
    let inner_y = y + (GAUGE_INNER.y - GAUGE_FRAME.y) * scale;
    let inner_w = GAUGE_INNER.w * scale;
    let inner_h = GAUGE_INNER.h * scale;

    // 中身を先に描いて、その上に枠を重ねる
    let fill_w = inner_w * ratio.clamp(0.0, 1.0);
    let fill_x = if from_right { inner_x + inner_w - fill_w } else { inner_x };
    draw_rectangle(inner_x, inner_y, inner_w, inner_h, Color::new(0.15, 0.15, 0.15, 0.8));
    draw_rectangle(fill_x, inner_y, fill_w, inner_h, color);

    draw_texture_ex(
        frame,
        x,
        y,
        WHITE,
        DrawTextureParams {
            source: Some(GAUGE_FRAME),
            dest_size: Some(vec2(width, GAUGE_FRAME.h * scale)),
            ..Default::default()
        },
    );
}

// 試合の進行状態
#[derive(Clone, Copy, PartialEq)]
enum GameState {
    Title,          // メニュー画面
    Countdown(f32), // 開始までの残り秒数
    Playing,        // 対戦中
    Ko(f32),        // KO演出の経過秒数
}

const COUNTDOWN_SECONDS: f32 = 3.0;

// 浮かび上がるダメージの数字
struct DamagePopup {
    x: f32,
    y: f32,
    amount: f32,
    timer: f32, // 残りの表示時間
}

// KO演出の時間（秒）
const KO_ZOOM_SECONDS: f32 = 1.2; // 負けた側をズーム
const KO_DARK_SECONDS: f32 = 1.0; // 画面を暗くする
const KO_SCORE_SECONDS: f32 = 1.2; // 勝利数が増える
const KO_ZOOM: f32 = 2.2;

const POPUP_SECONDS: f32 = 0.8;
const MENU: [&str; 2] = ["START", "TRAINING MODE"];

// 1P と 2P を初期位置で作る
fn new_fighters() -> (Fighter, Fighter) {
    let y = screen_height() * 0.75 - 128.0 * CHAR_SCALE;
    (
        // 左：自分（1P、右向き、通常色）
        Fighter::new(150.0, y, false, WHITE),
        // 右：敵（2P、左向き、少し赤みがかった色で区別）
        Fighter::new(500.0, y, true, Color::new(1.0, 0.75, 0.75, 1.0)),
    )
}

// 画面の横中央に文字を描画する
fn draw_text_center(text: &str, y: f32, font_size: u16, color: Color) {
    let size = measure_text(text, None, font_size, 1.0);
    draw_text(text, (screen_width() - size.width) / 2.0, y, font_size as f32, color);
}

// macroquad は mp3 を再生できないので、読み込み時に WAV(16bit ステレオ) へ変換する
fn mp3_to_wav(data: Vec<u8>) -> Result<Vec<u8>, AudioError> {
    let stream = MediaSourceStream::new(Box::new(std::io::Cursor::new(data)), Default::default());
    let mut format = symphonia::default::get_probe()
        .format(&Default::default(), stream, &Default::default(), &Default::default())?
        .format;
    let track = format
        .default_track()
        .ok_or(AudioError::Unsupported("no audio track"))?;
    let track_id = track.id;
    let mut decoder =
        symphonia::default::get_codecs().make(&track.codec_params, &Default::default())?;

    let mut pcm: Vec<u8> = Vec::new();
    let mut sample_rate = 44100;
    // ファイル末尾に達すると next_packet がエラーを返して終了する
    while let Ok(packet) = format.next_packet() {
        if packet.track_id() != track_id {
            continue;
        }
        let decoded = match decoder.decode(&packet) {
            Ok(decoded) => decoded,
            Err(AudioError::DecodeError(_)) => continue, // 壊れたフレームは飛ばす
            Err(e) => return Err(e),
        };
        let spec = *decoded.spec();
        sample_rate = spec.rate;
        let channels = spec.channels.count();
        let mut buffer = SampleBuffer::<i16>::new(decoded.capacity() as u64, spec);
        buffer.copy_interleaved_ref(decoded);
        for frame in buffer.samples().chunks(channels) {
            let left = frame[0];
            let right = *frame.get(1).unwrap_or(&left);
            pcm.extend_from_slice(&left.to_le_bytes());
            pcm.extend_from_slice(&right.to_le_bytes());
        }
    }

    let mut wav = Vec::with_capacity(44 + pcm.len());
    wav.extend_from_slice(b"RIFF");
    wav.extend_from_slice(&(36 + pcm.len() as u32).to_le_bytes());
    wav.extend_from_slice(b"WAVEfmt ");
    wav.extend_from_slice(&16u32.to_le_bytes());
    wav.extend_from_slice(&1u16.to_le_bytes()); // PCM
    wav.extend_from_slice(&2u16.to_le_bytes()); // ステレオ
    wav.extend_from_slice(&sample_rate.to_le_bytes());
    wav.extend_from_slice(&(sample_rate * 4).to_le_bytes());
    wav.extend_from_slice(&4u16.to_le_bytes());
    wav.extend_from_slice(&16u16.to_le_bytes());
    wav.extend_from_slice(b"data");
    wav.extend_from_slice(&(pcm.len() as u32).to_le_bytes());
    wav.extend_from_slice(&pcm);
    Ok(wav)
}

async fn load_mp3(path: &str) -> Sound {
    let data = load_file(path).await.unwrap();
    let wav = mp3_to_wav(data).unwrap();
    load_sound_from_bytes(&wav).await.unwrap()
}

struct Fighter {
    x: f32,
    y: f32,
    vy: f32,
    is_grounded: bool,
    width: f32,
    height: f32,
    speed: f32,
    state: AnimState,
    current_frame: usize,
    anim_timer: f32,
    anim_interval: f32,
    facing_left: bool,
    hit_stun_timer: f32,  // 被弾硬直の残り時間
    attack_has_hit: bool, // 1回の攻撃で多段ヒットしないためのフラグ
    tint: Color,          // 自分と敵を区別するための色調
    spirit: f32,          // 精神力
    state_timer: f32,     // 突進・回避の残り時間
    dash_window: f32,     // 突進後、必殺技を受け付ける残り時間
    dodge_cooldown: f32,
    stamina: f32,
    attack_started: bool, // このフレームで攻撃を出したか（効果音用）
    damage_taken: Option<f32>, // 受けたダメージ（数字表示用）
    exhausted_timer: f32,      // 体力切れの残り時間
    knocked_out: bool,
    invincible_timer: f32,
    hit_count: u32, // パンチ・キックを受けた回数
    hit_pose: HitPose,
    throwing: bool, // 投げが決まって、2人分の画像を再生中
}

impl Fighter {
    fn new(x: f32, y: f32, facing_left: bool, tint: Color) -> Self {
        Self {
            x,
            y,
            vy: 0.0,
            is_grounded: false,
            width: 128.0 * CHAR_SCALE,
            height: 128.0 * CHAR_SCALE,
            speed: 250.0,
            state: AnimState::Idle,
            current_frame: 0,
            anim_timer: 0.0,
            anim_interval: 0.1,
            facing_left,
            hit_stun_timer: 0.0,
            attack_has_hit: false,
            tint,
            spirit: 0.0,
            state_timer: 0.0,
            dash_window: 0.0,
            dodge_cooldown: 0.0,
            stamina: STAMINA_MAX,
            attack_started: false,
            damage_taken: None,
            exhausted_timer: 0.0,
            knocked_out: false,
            invincible_timer: 0.0,
            hit_count: 0,
            hit_pose: HitPose::Light,
            throwing: false,
        }
    }

    fn is_attacking(&self) -> bool {
        matches!(self.state, AnimState::Attack(_))
    }

    fn is_tokon(&self) -> bool {
        self.spirit >= SPIRIT_MAX
    }

    fn add_spirit(&mut self, amount: f32) {
        self.spirit = (self.spirit + amount).min(SPIRIT_MAX);
    }

    fn direction(&self) -> f32 {
        if self.facing_left { -1.0 } else { 1.0 }
    }

    // 出している技と、当たり判定（攻撃の3コマ目。殴りは2～3コマ目）
    fn get_attack(&self) -> Option<(Move, Rect)> {
        let AnimState::Attack(mv) = self.state else {
            return None;
        };
        if self.throwing {
            return None;
        }
        let active = self.current_frame == 2 || (mv == Move::Punch && self.current_frame == 1);
        if !active {
            return None;
        }
        let reach = mv.data().reach * CHAR_SCALE;
        let hit_x = if self.facing_left {
            self.x + 40.0 * CHAR_SCALE - reach
        } else {
            self.x + self.width - 40.0 * CHAR_SCALE
        };
        // (上端, 高さ)。パンチは (20, 88) でリーチ 65
        let (top, height) = match mv {
            Move::TokonOsoto | Move::TokonOgoshi => (self.y - 150.0 * CHAR_SCALE, self.height + 150.0 * CHAR_SCALE),
            Move::Kick => (self.y + 80.0 * CHAR_SCALE, 45.0 * CHAR_SCALE),        // 足元
            Move::Osoto => (self.y - 10.0 * CHAR_SCALE, 125.0 * CHAR_SCALE),      // 上に大きい
            _ => (self.y + 20.0 * CHAR_SCALE, self.height - 40.0 * CHAR_SCALE),
        };
        Some((mv, Rect::new(hit_x, top, reach, height)))
    }

    // 体の当たり判定（食らい判定）
    fn get_hurtbox(&self) -> Rect {
        let (side, top) = (24.0 * CHAR_SCALE, 10.0 * CHAR_SCALE);
        Rect::new(self.x + side, self.y + top, self.width - side * 2.0, self.height - top)
    }

    // スタミナが0のときにダメージを受けると負け
    fn apply_damage(&mut self, mv: Move) {
        // パンチ・キックは合計5回ごと、技は1回ごとに無敵になる
        if matches!(mv, Move::Punch | Move::Kick) {
            self.hit_count += 1;
            if self.hit_count >= HITS_FOR_INVINCIBLE {
                self.hit_count = 0;
                self.invincible_timer = INVINCIBLE_SECONDS;
            }
        } else {
            self.invincible_timer = INVINCIBLE_SECONDS;
        }

        let damage = mv.data().damage;
        self.damage_taken = Some(damage);
        if self.stamina <= 0.0 {
            self.knocked_out = true;
            return;
        }
        self.stamina = (self.stamina - damage).max(0.0);
        if self.stamina <= 0.0 {
            self.exhausted_timer = EXHAUSTED_SECONDS;
        }
    }

    // この攻撃の判定が終わった（当たった・防いだ・回避した）なら true を返す
    fn take_hit(&mut self, mv: Move, attacker_direction: f32) -> bool {
        let data = mv.data();
        // 回避はすべての技に有効
        if self.state == AnimState::Dodge {
            return true;
        }
        // 無敵中は通常技が当たらない（闘魂必殺は貫通する）
        if self.invincible_timer > 0.0 && !mv.is_tokon() {
            return false;
        }
        // 突進の移動中は通常技に対して無敵（闘魂必殺は回避でしか防げない）
        if self.state == AnimState::Dash && !mv.is_tokon() {
            return false;
        }
        // 通常の投げ技は空中の相手に当たらない
        if data.throw && !mv.is_tokon() && !self.is_grounded {
            return false;
        }
        // ガードは通常技（投げを含む）に有効
        if self.state == AnimState::Guard && !mv.is_tokon() {
            self.x += 15.0 * attacker_direction;
            return true;
        }
        // 闘魂必殺を出している最中は、ダメージを受けても技が止まらない
        if matches!(self.state, AnimState::Attack(own) if own.is_tokon()) {
            self.apply_damage(mv);
            return true;
        }

        self.apply_damage(mv);
        self.add_spirit(data.damage * 0.5);
        self.state = AnimState::Hit;
        self.current_frame = 0;
        self.dash_window = 0.0;
        self.throwing = false;
        if data.throw {
            // 投げの画像が終わるまで＋倒れている時間だけ動けない
            self.hit_pose = HitPose::Down;
            self.hit_stun_timer = data.frame_time * 4.0 + DOWN_SECONDS;
        } else {
            self.hit_pose = if !self.is_grounded {
                HitPose::Airborne
            } else if mv == Move::Kick {
                HitPose::Body
            } else {
                HitPose::Light
            };
            self.hit_stun_timer = 0.35;
            self.x += 30.0 * attacker_direction;
        }
        true
    }

    // 相手に攻撃を当てる。投げが決まったら投げの画像を最初から再生する
    fn strike(&mut self, mv: Move, victim: &mut Fighter) {
        self.attack_has_hit = victim.take_hit(mv, self.direction());
        let caught = mv.data().throw
            && self.attack_has_hit
            && victim.state == AnimState::Hit
            && self.state == AnimState::Attack(mv);
        if caught {
            self.throwing = true;
            self.current_frame = 0;
            self.anim_timer = 0.0;
        }
    }

    fn start_move(&mut self, mv: Move) {
        self.state = AnimState::Attack(mv);
        self.current_frame = 0;
        self.anim_timer = 0.0;
        self.attack_has_hit = false;
        self.attack_started = true;
        self.throwing = false;
        self.dash_window = 0.0;
        self.add_spirit(mv.data().spirit);
        if mv.is_tokon() {
            self.spirit = 0.0;
        }
    }

    // 入力されたコマンドから技を決める
    fn choose_move(&self, input: Input) -> Option<Move> {
        let special = self.is_tokon() && self.dash_window > 0.0;
        if input.kick {
            Some(if input.forward {
                if special { Move::TokonOsoto } else { Move::Osoto }
            } else if input.back {
                if special { Move::TokonOgoshi } else { Move::Ogoshi }
            } else {
                Move::Kick
            })
        } else if input.punch {
            Some(if input.back { Move::Seoi } else { Move::Punch })
        } else {
            None
        }
    }

    fn update(&mut self, dt: f32, textures: &FighterTextures, input: Input, opponent_x: f32, opponent_attacking: bool) {
        self.attack_started = false;
        self.exhausted_timer -= dt;
        self.invincible_timer -= dt;
        if self.exhausted_timer <= 0.0 {
            self.stamina = (self.stamina + STAMINA_RECOVERY * dt).min(STAMINA_MAX);
        }
        if self.stamina <= PINCH_STAMINA {
            self.add_spirit(PINCH_SPIRIT * dt);
        }
        self.dash_window -= dt;
        self.dodge_cooldown -= dt;

        if self.state == AnimState::Hit {
            self.hit_stun_timer -= dt;
            if self.hit_stun_timer <= 0.0 {
                self.state = AnimState::Idle;
                self.current_frame = 0;
            }
            self.apply_physics(dt);
            return;
        }

        let mut is_moving = false;

        if !self.is_attacking() && self.state != AnimState::Dodge {
            // 常に相手の方を向く（突進中は向きを変えない）
            if self.state != AnimState::Dash {
                self.facing_left = opponent_x < self.x;
            }

            if let Some(mv) = self.choose_move(input) {
                self.start_move(mv);
            } else if input.dodge && self.is_grounded && self.dodge_cooldown <= 0.0 {
                self.state = AnimState::Dodge;
                self.state_timer = 0.3;
                self.dodge_cooldown = 0.7;
                self.dash_window = 0.0;
            } else if input.dash && self.is_grounded {
                self.state = AnimState::Dash;
                self.state_timer = 0.3;
                self.dash_window = 0.6;
            } else if self.state != AnimState::Dash {
                // 相手が近くで攻撃中に後ろを押すとガード。それ以外は後ろ歩き
                let threatened = opponent_attacking && (opponent_x - self.x).abs() < GUARD_DISTANCE;
                if input.back && threatened && self.is_grounded {
                    self.state = AnimState::Guard;
                } else {
                    if self.state == AnimState::Guard {
                        self.state = AnimState::Idle;
                    }
                    if input.forward != input.back {
                        let sign = if input.forward { 1.0 } else { -1.0 };
                        self.x += self.speed * dt * sign * self.direction();
                        is_moving = true;
                    }
                    if self.is_grounded && input.jump {
                        self.vy = -550.0;
                        self.is_grounded = false;
                    }
                }
            }
        }

        self.apply_physics(dt);

        // 相手の目の前まで来たら、それ以上踏み込まない（すり抜け防止）
        let gap = ((opponent_x - self.x).abs() - RUSH_STOP).max(0.0);

        match self.state {
            AnimState::Attack(mv) => {
                let data = mv.data();
                if mv.is_tokon() {
                    // 出始めは相手を追いかける
                    if self.current_frame < 2 {
                        self.facing_left = opponent_x < self.x;
                        self.x += (RUSH_SPEED * dt).min(gap) * self.direction();
                    }
                } else if self.current_frame < 3 && !self.attack_has_hit {
                    self.x += (data.lunge * dt).min(gap) * self.direction();
                }
                self.anim_timer += dt;
                if self.anim_timer >= data.frame_time {
                    self.anim_timer -= data.frame_time;
                    self.current_frame += 1;
                    if self.current_frame >= 4 {
                        self.state = AnimState::Idle;
                        self.current_frame = 0;
                        self.throwing = false;
                    }
                }
            }
            AnimState::Dash => {
                let step = (RUSH_SPEED * dt).min(gap);
                self.x += step * self.direction();
                self.state_timer -= dt;
                // 相手の目の前に着いたら終了
                if step >= gap || self.state_timer <= 0.0 {
                    self.state = AnimState::Idle;
                }
            }
            AnimState::Dodge => {
                self.x -= 350.0 * dt * self.direction();
                self.state_timer -= dt;
                if self.state_timer <= 0.0 {
                    self.state = AnimState::Idle;
                }
            }
            AnimState::Guard | AnimState::Hit => {}
            AnimState::Idle | AnimState::Walk => {
                let next_state = if is_moving && self.is_grounded {
                    AnimState::Walk
                } else {
                    AnimState::Idle
                };
                if self.state != next_state {
                    self.state = next_state;
                    self.current_frame = 0;
                    self.anim_timer = 0.0;
                }
                // 歩きの画像はないので、待機の画像を使う
                let frame_count = textures.idle.len();
                self.anim_timer += dt;
                while self.anim_timer >= self.anim_interval {
                    self.anim_timer -= self.anim_interval;
                    self.current_frame = (self.current_frame + 1) % frame_count;
                }
            }
        }
    }

    fn apply_physics(&mut self, dt: f32) {
        let gravity = 1400.0;
        self.vy += gravity * dt;
        self.y += self.vy * dt;

        let ground_y = screen_height() * 0.75;
        if self.y + self.height >= ground_y - 1.0 && self.vy >= 0.0 {
            self.y = ground_y - self.height;
            self.vy = 0.0;
            self.is_grounded = true;
        } else {
            self.is_grounded = false;
        }

        self.x = self.x.clamp(0.0, screen_width() - self.width);
    }

    fn draw(&self, textures: &FighterTextures) {
        let sprite = match self.state {
            AnimState::Idle | AnimState::Walk => &textures.idle[self.current_frame],
            AnimState::Attack(mv) => match mv {
                Move::Punch => &textures.punch[self.current_frame],
                Move::Kick => &textures.kick[self.current_frame],
                // 投げは決まるまで（空振りも）は手を伸ばす姿勢
                _ if !self.throwing => &textures.punch[usize::from(self.current_frame >= 2)],
                Move::Osoto | Move::TokonOsoto => &textures.osoto[self.current_frame],
                Move::Ogoshi | Move::TokonOgoshi => &textures.ogoshi[self.current_frame],
                Move::Seoi => &textures.seoi[self.current_frame],
            },
            // 突進・回避・ガード専用の画像はないので流用
            AnimState::Dash | AnimState::Guard => &textures.punch[0],
            AnimState::Dodge => &textures.idle[1],
            AnimState::Hit => &textures.hit[self.hit_pose as usize],
        };

        let mut color = self.tint;
        if self.is_tokon() {
            color.g *= 0.75 + 0.25 * (get_time() * 10.0).sin() as f32;
            color.b *= 0.5;
        }
        // 回避中と突進中は半透明
        if matches!(self.state, AnimState::Dodge | AnimState::Dash) {
            color.a = 0.45;
        }

        // 無敵中は点滅
        if self.invincible_timer > 0.0 && (get_time() * 12.0) as i64 % 2 == 0 {
            color.a = 0.3;
        }

        let size = vec2(sprite.tex.width(), sprite.tex.height()) * sprite.scale;
        // 左向きは画像を反転するので、中心の位置も左右反対になる
        let anchor = if self.facing_left { sprite.tex.width() - sprite.anchor } else { sprite.anchor };
        draw_texture_ex(
            &sprite.tex,
            self.x + self.width / 2.0 - anchor * sprite.scale,
            self.y + self.height - size.y + sprite.foot * sprite.scale,
            color,
            DrawTextureParams {
                flip_x: self.facing_left,
                dest_size: Some(size),
                ..Default::default()
            },
        );
    }
}

const WIN_POINTS: u32 = 5; // 先にこの点数を取った側の勝ち
const SE_VOLUME: f32 = 0.25; // 蹴り・パンチの音量（0.0～1.0）
const THROW_VOLUME: f32 = 0.6; // 投げ技の音量
const PAUSE_MENU: [&str; 4] = ["ゲームに戻る", "技表", "やり直し", "ホーム画面"];

// 日本語フォントで、x を中心に文字を描く
fn draw_jp(font: &Font, text: &str, x: f32, y: f32, size: u16, color: Color) {
    let width = measure_text(text, Some(font), size, 1.0).width;
    let params = TextParams { font: Some(font), font_size: size, color, ..Default::default() };
    draw_text_ex(text, x - width / 2.0, y, params);
}

// 技表。ダメージは Move::data() から取るので、性能を変えると表にも反映される
fn draw_move_list(font: &Font) {
    draw_rectangle(0.0, 0.0, screen_width(), screen_height(), Color::new(0.0, 0.0, 0.0, 0.9));
    let cx = screen_width() / 2.0;
    let columns = [cx - 280.0, cx - 80.0, cx + 100.0, cx + 280.0];
    draw_jp(font, "技表", cx, 60.0, 40, ORANGE);

    let rows = [
        ("殴り", "G", "F", Some(Move::Punch)),
        ("蹴り", "K", "R", Some(Move::Kick)),
        ("大外", "→+K", "→+R", Some(Move::Osoto)),
        ("大腰", "←+K", "←+R", Some(Move::Ogoshi)),
        ("背負投", "←+G", "←+F", Some(Move::Seoi)),
        ("闘魂大外", "→→ →+K", "→→ →+R", Some(Move::TokonOsoto)),
        ("闘魂大腰", "→→ ←+K", "→→ ←+R", Some(Move::TokonOgoshi)),
        ("突進", "→→", "→→", None),
        ("回避", "↓", "S", None),
        ("ガード", "←", "←", None),
        ("ジャンプ", "↑", "W", None),
    ];
    for (x, head) in columns.iter().zip(["技", "1P", "2P", "ダメージ"]) {
        draw_jp(font, head, *x, 110.0, 24, SKYBLUE);
    }
    for (i, (name, p1, p2, mv)) in rows.iter().enumerate() {
        let y = 148.0 + i as f32 * 33.0;
        let damage = mv.map_or("-".to_string(), |m| format!("{}", m.data().damage));
        for (x, text) in columns.iter().zip([*name, *p1, *p2, damage.as_str()]) {
            draw_jp(font, text, *x, y, 24, WHITE);
        }
    }
    let notes = [
        "→は前、←は後ろ（2PはA/Dキー）。ガードは相手の攻撃中",
        "闘魂必殺は精神力が満タンのとき。F1: CPU / 2人対戦",
        "Esc / Enter: もどる",
    ];
    for (i, note) in notes.iter().enumerate() {
        draw_jp(font, note, cx, screen_height() - 75.0 + i as f32 * 28.0, 20, LIGHTGRAY);
    }
}

#[macroquad::main("2P Fighting Game")]
async fn main() {
    let bg_texture = load_texture("assets/bg.png").await.unwrap();
    let textures = FighterTextures::load().await;
    let gauge_texture = load_texture("assets/gauge.png").await.unwrap();
    let pause_title = load_image("pause_title").await;
    let font = load_ttf_font("assets/jp_font.otf").await.unwrap();
    let punch_sounds = [
        load_mp3("assets/punch_mp3_1.mp3").await,
        load_mp3("assets/punch_mp3_2.mp3").await,
    ];

    // 順番: 大腰、大外、背負投
    let throw_sounds = [
        load_mp3("assets/01_ogoshi_voice.mp3").await,
        load_mp3("assets/02_osotogari_voice.mp3").await,
        load_mp3("assets/03_seoinage_voice.mp3").await,
    ];

    let (mut player1, mut player2) = new_fighters();
    rand::srand(macroquad::miniquad::date::now() as u64);
    let mut ai = Ai::new();
    let mut vs_cpu = true; // F1で切り替え
    let mut game_state = GameState::Title;
    let mut selected = 0;
    let mut training = false;
    let mut paused = false;
    let mut pause_selected = 0;
    let mut show_moves = false;
    let mut popups: Vec<DamagePopup> = Vec::new();
    let mut wins = [0u32; 2];
    let mut keyboard1 = Keyboard::default();
    let mut keyboard2 = Keyboard::default();

    loop {
        let dt = if paused { 0.0 } else { get_frame_time() };
        let entered = is_key_pressed(KeyCode::Enter) || is_key_pressed(KeyCode::KpEnter);
        if is_key_pressed(KeyCode::F1) {
            vs_cpu = !vs_cpu;
            ai = Ai::new();
        }

        // 1. 進行状態の更新
        match game_state {
            GameState::Title => {
                if is_key_pressed(KeyCode::Up) || is_key_pressed(KeyCode::Down) {
                    selected = 1 - selected;
                }
                if entered {
                    training = selected == 1;
                    (player1, player2) = new_fighters();
                    ai = Ai::new();
                    popups.clear();
                    wins = [0, 0];
                    game_state = if training {
                        GameState::Playing
                    } else {
                        GameState::Countdown(COUNTDOWN_SECONDS)
                    };
                }
            }
            GameState::Countdown(remaining) => {
                let remaining = remaining - dt;
                game_state = if remaining > 0.0 {
                    GameState::Countdown(remaining)
                } else {
                    GameState::Playing
                };
            }
            GameState::Playing => {}
            GameState::Ko(elapsed) => {
                let next = elapsed + dt;
                let count_at = KO_ZOOM_SECONDS + KO_DARK_SECONDS;
                if elapsed < count_at && next >= count_at && player1.knocked_out != player2.knocked_out {
                    wins[if player1.knocked_out { 1 } else { 0 }] += 1;
                }
                let match_over = wins.iter().any(|&w| w >= WIN_POINTS);
                if match_over && next >= count_at && entered {
                    game_state = GameState::Title;
                } else if !match_over && next >= count_at + KO_SCORE_SECONDS {
                    (player1, player2) = new_fighters();
                    ai = Ai::new();
                    popups.clear();
                    game_state = GameState::Countdown(COUNTDOWN_SECONDS);
                } else {
                    game_state = GameState::Ko(next);
                }
            }
        }

        // 2. 一時停止メニュー
        let buttons = [0.0, 1.0, 2.0, 3.0].map(|i| {
            Rect::new(screen_width() / 2.0 - 140.0, screen_height() * 0.38 + i * 70.0, 280.0, 56.0)
        });
        let match_over = wins.iter().any(|&w| w >= WIN_POINTS);
        let escape = is_key_pressed(KeyCode::Escape);
        if show_moves {
            if escape || entered || is_mouse_button_pressed(MouseButton::Left) {
                show_moves = false;
            }
        } else if escape && game_state != GameState::Title && !match_over {
            paused = !paused;
            pause_selected = 0;
        } else if paused {
            if is_key_pressed(KeyCode::Up) {
                pause_selected = (pause_selected + PAUSE_MENU.len() - 1) % PAUSE_MENU.len();
            }
            if is_key_pressed(KeyCode::Down) {
                pause_selected = (pause_selected + 1) % PAUSE_MENU.len();
            }
            let mouse: Vec2 = mouse_position().into();
            let hovered = buttons.iter().position(|button| button.contains(mouse));
            if let Some(i) = hovered {
                if mouse_delta_position() != Vec2::ZERO {
                    pause_selected = i;
                }
            }
            let clicked = hovered.filter(|_| is_mouse_button_pressed(MouseButton::Left));
            match clicked.or(entered.then_some(pause_selected)) {
                Some(0) => paused = false,
                Some(1) => show_moves = true,
                Some(2) => {
                    paused = false;
                    (player1, player2) = new_fighters();
                    ai = Ai::new();
                    popups.clear();
                    wins = [0, 0];
                    game_state = if training {
                        GameState::Playing
                    } else {
                        GameState::Countdown(COUNTDOWN_SECONDS)
                    };
                }
                Some(_) => {
                    paused = false;
                    game_state = GameState::Title;
                }
                None => {}
            }
        }

        // 3. キャラの更新（対戦中以外は入力を受け付けない）
        let playing = game_state == GameState::Playing && !paused;
        // 停止をまたいだ2回押しが突進にならないようにする
        if !playing {
            keyboard1 = Keyboard::default();
            keyboard2 = Keyboard::default();
        }
        let input1 = if playing {
            keyboard1.read(dt, true, player1.facing_left)
        } else {
            Input::default()
        };
        let input2 = if !playing || training {
            Input::default()
        } else if vs_cpu {
            ai.think(dt, &player2, &player1)
        } else {
            keyboard2.read(dt, false, player2.facing_left)
        };
        if paused {
            // 何も動かさない
        } else if let GameState::Ko(_) = game_state {
            player1.apply_physics(dt);
            player2.apply_physics(dt);
        } else {
            // 攻撃中かどうかは更新前の値を使い、1Pと2Pの条件をそろえる
            let (attack1, attack2) = (player1.is_attacking(), player2.is_attacking());
            let (throw1, throw2) = (player1.throwing, player2.throwing);
            player1.update(dt, &textures, input1, player2.x, attack2);
            player2.update(dt, &textures, input2, player1.x, attack1);
            if throw1 && !player1.throwing {
                finish_throw(&player1, &mut player2);
            }
            if throw2 && !player2.throwing {
                finish_throw(&player2, &mut player1);
            }
        }

        for fighter in [&player1, &player2] {
            // 投げ技は当たったときに専用の音を鳴らすので、ここは殴りと蹴りだけ
            let strike = matches!(fighter.state, AnimState::Attack(Move::Punch | Move::Kick));
            if playing && fighter.attack_started && strike {
                let index = rand::gen_range(0, punch_sounds.len());
                let params = PlaySoundParams { looped: false, volume: SE_VOLUME };
                play_sound(&punch_sounds[index], params);
            }
        }

        // 4. 当たり判定（対戦中だけ）
        let hit1 = player1.get_attack().filter(|(_, hitbox)| {
            playing && !player1.attack_has_hit && hitbox.overlaps(&player2.get_hurtbox())
        });
        let hit2 = player2.get_attack().filter(|(_, hitbox)| {
            playing && !player2.attack_has_hit && hitbox.overlaps(&player1.get_hurtbox())
        });
        match (hit1, hit2) {
            (Some((mv1, _)), Some((mv2, _))) if !mv1.is_tokon() && !mv2.is_tokon() => {
                player1.attack_has_hit = true;
                player2.attack_has_hit = true;
            }
            _ => {
                if let Some((mv, _)) = hit1 {
                    player1.strike(mv, &mut player2);
                }
                if let Some((mv, _)) = hit2 {
                    player2.strike(mv, &mut player1);
                }
            }
        }
        // 投げが決まった（ダメージが入った）ら、技ごとの音を鳴らす
        for (hit, target) in [(hit1, &player2), (hit2, &player1)] {
            let Some((mv, _)) = hit else { continue };
            if target.damage_taken.is_none() {
                continue; // ガード・回避・無敵
            }
            let index = match mv {
                Move::Ogoshi | Move::TokonOgoshi => 0,
                Move::Osoto | Move::TokonOsoto => 1,
                Move::Seoi => 2,
                Move::Punch | Move::Kick => continue,
            };
            let params = PlaySoundParams { looped: false, volume: THROW_VOLUME };
            play_sound(&throw_sounds[index], params);
        }

        if training {
            player1.knocked_out = false;
            player2.knocked_out = false;
        } else if playing
            && (player1.knocked_out || player2.knocked_out)
            && !player1.throwing
            && !player2.throwing
        {
            // 投げで決着した場合は、投げの画像が終わってからKO演出に入る
            game_state = GameState::Ko(0.0);
            for fighter in [&mut player1, &mut player2] {
                fighter.state = if fighter.knocked_out { AnimState::Hit } else { AnimState::Idle };
                fighter.current_frame = 0;
            }
        }

        for fighter in [&mut player1, &mut player2] {
            if let Some(amount) = fighter.damage_taken.take() {
                let x = fighter.x + fighter.width / 2.0;
                popups.push(DamagePopup { x, y: fighter.y, amount, timer: POPUP_SECONDS });
            }
        }
        for popup in &mut popups {
            popup.timer -= dt;
            popup.y -= 60.0 * dt;
        }
        popups.retain(|popup| popup.timer > 0.0);

        // 5. 描画
        clear_background(BLACK);
        if let GameState::Ko(elapsed) = game_state {
            let loser = if player1.knocked_out { &player1 } else { &player2 };
            let t = (elapsed / 0.5).min(1.0);
            let zoom = 1.0 + (KO_ZOOM - 1.0) * t;
            let screen = vec2(screen_width(), screen_height());
            let center = screen / 2.0;
            let focus = vec2(loser.x + loser.width / 2.0, loser.y + loser.height / 2.0);
            let half = center / zoom;
            let target = center.lerp(focus, t).clamp(half, screen - half);
            set_camera(&Camera2D {
                target,
                zoom: vec2(2.0 * zoom / screen.x, 2.0 * zoom / screen.y),
                ..Default::default()
            });
        }
        let dest_size = Some(vec2(screen_width(), screen_height()));
        draw_texture_ex(&bg_texture, 0.0, 0.0, WHITE, DrawTextureParams { dest_size, ..Default::default() });
        if game_state == GameState::Title {
            set_default_camera();
            for (i, label) in MENU.iter().enumerate() {
                let (text, color) = if i == selected {
                    (format!("> {} <", label), YELLOW)
                } else {
                    (label.to_string(), WHITE)
                };
                let y = screen_height() * 0.42 + i as f32 * 70.0;
                let size = measure_text(&text, None, 56, 1.0);
                let x = (screen_width() - size.width) / 2.0;
                draw_text(&text, x + 3.0, y + 3.0, 56.0, BLACK);
                draw_text(&text, x, y, 56.0, color);
            }
            draw_text_center("Up/Down: Select  Enter: OK", screen_height() - 30.0, 24, WHITE);
            next_frame().await;
            continue;
        }

        // 投げの画像には相手も描かれているので、投げられている側は描かない
        if !player2.throwing {
            player1.draw(&textures);
        }
        if !player1.throwing {
            player2.draw(&textures);
        }
        set_default_camera();

        if matches!(game_state, GameState::Countdown(_)) {
            draw_rectangle(0.0, 0.0, screen_width(), screen_height(), Color::new(0.0, 0.0, 0.0, 0.5));
        }
        draw_text("Pause/Esc", 15.0, 35.0, 32.0, BLACK);

        let gauge_w = screen_width() * 0.4;
        let spirit_w = screen_width() * 0.3;
        for (fighter, right) in [(&player1, false), (&player2, true)] {
            let place = |w: f32| if right { screen_width() - w - 15.0 } else { 15.0 };
            draw_gauge(&gauge_texture, place(gauge_w), 60.0, gauge_w, fighter.stamina / STAMINA_MAX, right, ORANGE);
            let color = if fighter.is_tokon() { RED } else { SKYBLUE };
            draw_gauge(&gauge_texture, place(spirit_w), 104.0, spirit_w, fighter.spirit / SPIRIT_MAX, right, color);
            if fighter.is_tokon() {
                draw_text("TOKON!", place(100.0), 160.0, 30.0, RED);
            }
        }
        for popup in &popups {
            let text = format!("{}", popup.amount);
            draw_text(&text, popup.x - 12.0, popup.y + 2.0, 40.0, BLACK);
            draw_text(&text, popup.x - 14.0, popup.y, 40.0, YELLOW);
        }

        let mut score_scale = 1.0;
        if let GameState::Ko(elapsed) = game_state {
            if elapsed >= KO_ZOOM_SECONDS {
                draw_rectangle(0.0, 0.0, screen_width(), screen_height(), Color::new(0.0, 0.0, 0.0, 0.75));
            }
            let since_count = elapsed - KO_ZOOM_SECONDS - KO_DARK_SECONDS;
            if since_count >= 0.0 {
                score_scale = 2.0 + (1.0 - since_count / 0.4).max(0.0);
            }
            // 5点目が決まるKOだけ「K.O」を出す（加点前は「あと1点の側が勝つか」で判定）
            let final_ko = if since_count < 0.0 {
                let winner = if player1.knocked_out { 1 } else { 0 };
                player1.knocked_out != player2.knocked_out && wins[winner] + 1 >= WIN_POINTS
            } else {
                wins.iter().any(|&w| w >= WIN_POINTS)
            };
            if final_ko {
                draw_text_center("K.O", screen_height() * 0.45, 180, RED);
            }
            if since_count >= 0.0 {
                if let Some(winner) = wins.iter().position(|&w| w >= WIN_POINTS) {
                    draw_text_center(&format!("{}P WIN!", winner + 1), screen_height() * 0.65, 90, YELLOW);
                    draw_text_center("Enter: Title", screen_height() * 0.78, 36, WHITE);
                }
            }
        }
        if !training {
            let score = format!("{} - {}", wins[0], wins[1]);
            draw_text_center(&score, 95.0 + 25.0 * (score_scale - 1.0), (48.0 * score_scale) as u16, WHITE);
        }
        if let GameState::Countdown(remaining) = game_state {
            draw_text_center(&format!("{}", remaining.ceil()), screen_height() * 0.45, 120, YELLOW);
        }

        if show_moves {
            draw_move_list(&font);
        } else if paused {
            draw_rectangle(0.0, 0.0, screen_width(), screen_height(), Color::new(0.0, 0.0, 0.0, 0.5));
            let center_x = screen_width() / 2.0;
            draw_texture(&pause_title, center_x - pause_title.width() / 2.0, screen_height() * 0.18, WHITE);
            for (i, (button, label)) in buttons.iter().zip(PAUSE_MENU).enumerate() {
                let color = if i == pause_selected { ORANGE } else { DARKGRAY };
                draw_rectangle(button.x, button.y, button.w, button.h, color);
                draw_rectangle_lines(button.x, button.y, button.w, button.h, 4.0, WHITE);
                draw_jp(&font, label, center_x, button.y + 38.0, 28, WHITE);
            }
        }
        next_frame().await
    }
}
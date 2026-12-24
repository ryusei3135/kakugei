use macroquad::prelude::*;
use macroquad::rand;

#[derive(PartialEq, Clone, Copy)]
enum AnimState {
    Idle,
    Walk,
    Punch,
    HighKick,
    Guard, // Shiftで防御（hit_pose_1）
    Hit,   // 攻撃を食らった状態（hit_pose_2）
}

// 共通のテクスチャセット（1Pと2Pで同じ画像を共有してメモリ節約）
struct FighterTextures {
    idle: Vec<Texture2D>,
    walk: Vec<Texture2D>,
    punch: Vec<Texture2D>,
    high_kick: Vec<Texture2D>,
    guard: Texture2D, // hit_pose_1
    hit: Texture2D,   // hit_pose_2
}

impl FighterTextures {
    async fn load() -> Self {
        let idle = vec![
            load_texture("assets/01_idle_1.png").await.unwrap(),
            load_texture("assets/02_idle_2.png").await.unwrap(),
        ];
        let walk = vec![
            load_texture("assets/04_walk_1.png").await.unwrap(),
            load_texture("assets/05_walk_2.png").await.unwrap(),
        ];
        let punch = vec![
            load_texture("assets/06_punch_1.png").await.unwrap(),
            load_texture("assets/07_punch_2.png").await.unwrap(),
        ];
        let high_kick = vec![
            load_texture("assets/08_high_kick_1.png").await.unwrap(),
            load_texture("assets/09_high_kick_2.png").await.unwrap(),
            load_texture("assets/10_high_kick_3.png").await.unwrap(),
        ];

        // ※ファイル名に番号（11_など）が付いている場合はここを書き換えてください
        let guard = load_texture("assets/hit_pose_1.png").await.unwrap();
        let hit = load_texture("assets/hit_pose_2.png").await.unwrap();

        for tex in idle
            .iter()
            .chain(walk.iter())
            .chain(punch.iter())
            .chain(high_kick.iter())
            .chain(std::iter::once(&guard))
            .chain(std::iter::once(&hit))
        {
            tex.set_filter(FilterMode::Nearest);
        }

        Self {
            idle,
            walk,
            punch,
            high_kick,
            guard,
            hit,
        }
    }
}

// 1フレーム分の操作入力（キーボードとCPUで共通）
#[derive(Default, Clone, Copy)]
struct Input {
    left: bool,
    right: bool,
    jump: bool,  // 押した瞬間だけ true
    punch: bool, // 押した瞬間だけ true
    kick: bool,  // 押した瞬間だけ true
    guard: bool, // 押している間 true
}

impl Input {
    // キー割り当て（1P = A/D/Space/W/Q/LeftShift、2P = 矢印キー/K/L/RightShift）
    fn from_keyboard(is_player1: bool) -> Self {
        let (left, right, jump, punch, kick, guard) = if is_player1 {
            (
                KeyCode::A,
                KeyCode::D,
                KeyCode::Space,
                KeyCode::W,
                KeyCode::Q,
                KeyCode::LeftShift,
            )
        } else {
            (
                KeyCode::Left,
                KeyCode::Right,
                KeyCode::Up,
                KeyCode::K,
                KeyCode::L,
                KeyCode::RightShift,
            )
        };

        Self {
            left: is_key_down(left),
            right: is_key_down(right),
            jump: is_key_pressed(jump),
            punch: is_key_pressed(punch),
            kick: is_key_pressed(kick),
            guard: is_key_down(guard),
        }
    }
}

#[derive(Clone, Copy)]
enum AiAction {
    Wait,
    Approach,
    Retreat,
    Punch,
    Kick,
}

// CPUの思考
struct Ai {
    action: AiAction,
    think_timer: f32,         // 次に行動を選び直すまでの時間
    guard_timer: f32,         // ガードを続ける残り時間
    saw_opponent_attack: bool, // 1回の攻撃につきガード判定は1回だけ
}

impl Ai {
    // 強さの調整用
    const GUARD_CHANCE: f32 = 0.4; // 相手の攻撃をガードする確率
    const THINK_MIN: f32 = 0.15; // 行動を選び直す間隔（短いほど強い）
    const THINK_MAX: f32 = 0.4;
    const ATTACK_RANGE: f32 = 120.0; // この距離以内なら攻撃が届く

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
        let dx = opponent.x - me.x;
        let distance = dx.abs();

        self.think_timer -= dt;
        self.guard_timer -= dt;

        // 相手が近くで攻撃を始めたら、一定確率でガードする
        if !opponent.is_attacking() {
            self.saw_opponent_attack = false;
        } else if !self.saw_opponent_attack && distance < Self::ATTACK_RANGE + 30.0 {
            self.saw_opponent_attack = true;
            if rand::gen_range(0.0, 1.0) < Self::GUARD_CHANCE {
                self.guard_timer = 0.35;
            }
        }

        // 被弾中・攻撃中は操作できない
        if me.state == AnimState::Hit || me.is_attacking() {
            return input;
        }

        if self.guard_timer > 0.0 {
            input.guard = true;
            return input;
        }

        if self.think_timer <= 0.0 {
            self.think_timer = rand::gen_range(Self::THINK_MIN, Self::THINK_MAX);
            let roll: f32 = rand::gen_range(0.0, 1.0);

            self.action = if distance > Self::ATTACK_RANGE {
                // 遠い：主に近づく
                if roll < 0.8 {
                    AiAction::Approach
                } else {
                    AiAction::Wait
                }
            } else if roll < 0.35 {
                AiAction::Punch
            } else if roll < 0.6 {
                AiAction::Kick
            } else if roll < 0.8 {
                AiAction::Retreat
            } else {
                AiAction::Wait
            };

            // たまにジャンプ
            input.jump = rand::gen_range(0.0, 1.0) < 0.05;
        }

        let toward_right = dx > 0.0;
        match self.action {
            AiAction::Wait => {}
            AiAction::Approach => {
                // 近づきすぎたら止まる
                if distance > Self::ATTACK_RANGE - 20.0 {
                    input.right = toward_right;
                    input.left = !toward_right;
                }
            }
            AiAction::Retreat => {
                input.right = !toward_right;
                input.left = toward_right;
            }
            AiAction::Punch | AiAction::Kick => {
                // 相手の方を向いてから攻撃する
                input.right = toward_right;
                input.left = !toward_right;
                input.punch = matches!(self.action, AiAction::Punch);
                input.kick = matches!(self.action, AiAction::Kick);
                // 攻撃は1回だけ
                self.action = AiAction::Wait;
            }
        }

        input
    }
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
}

impl Fighter {
    fn new(x: f32, y: f32, facing_left: bool, tint: Color) -> Self {
        Self {
            x,
            y,
            vy: 0.0,
            is_grounded: false,
            width: 128.0,
            height: 128.0,
            speed: 250.0,
            state: AnimState::Idle,
            current_frame: 0,
            anim_timer: 0.0,
            anim_interval: 0.1,
            facing_left,
            hit_stun_timer: 0.0,
            attack_has_hit: false,
            tint,
        }
    }

    fn is_attacking(&self) -> bool {
        matches!(self.state, AnimState::Punch | AnimState::HighKick)
    }

    // 攻撃の当たり判定（ヒットボックス）を返す
    fn get_attack_hitbox(&self) -> Option<Rect> {
        if !self.is_attacking() {
            return None;
        }
        // 攻撃の最後のコマ（拳や足が伸びきった瞬間）だけ当たり判定を出す
        let is_active_frame = match self.state {
            AnimState::Punch => self.current_frame == 1,
            AnimState::HighKick => self.current_frame == 2,
            _ => false,
        };
        if !is_active_frame {
            return None;
        }

        let reach = 50.0; // 攻撃のリーチ
        let hit_x = if self.facing_left {
            self.x - reach + 20.0
        } else {
            self.x + self.width - 20.0
        };
        Some(Rect::new(hit_x, self.y + 20.0, reach, self.height - 40.0))
    }

    // 体の当たり判定（食らい判定）
    fn get_hurtbox(&self) -> Rect {
        Rect::new(self.x + 24.0, self.y + 10.0, self.width - 48.0, self.height - 10.0)
    }

    // 攻撃を受けたときの処理
    fn take_hit(&mut self, attacker_facing_left: bool) {
        // Shiftガード中なら攻撃を無効化（少しだけ後ろに押し戻す）
        if self.state == AnimState::Guard {
            let push = if attacker_facing_left { -15.0 } else { 15.0 };
            self.x += push;
            return;
        }

        // ガードしていなければ被弾状態（hit_pose_2）にしてノックバック
        self.state = AnimState::Hit;
        self.hit_stun_timer = 0.35; // 0.35秒間 hit_pose_2 を表示
        self.current_frame = 0;
        let knockback = if attacker_facing_left { -40.0 } else { 40.0 };
        self.x += knockback;
    }

    fn update(&mut self, dt: f32, textures: &FighterTextures, input: Input) {
        // 1. 被弾硬直中の処理（操作不能）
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

        // 2. 攻撃中でない場合の行動入力
        if !self.is_attacking() {
            if input.guard && self.is_grounded {
                // Shift押下中はガード状態（hit_pose_1）
                self.state = AnimState::Guard;
            } else {
                if self.state == AnimState::Guard {
                    self.state = AnimState::Idle;
                }

                // 左右移動
                if input.right {
                    self.x += self.speed * dt;
                    self.facing_left = false;
                    is_moving = true;
                }
                if input.left {
                    self.x -= self.speed * dt;
                    self.facing_left = true;
                    is_moving = true;
                }

                // ジャンプ
                if self.is_grounded && input.jump {
                    self.vy = -550.0;
                    self.is_grounded = false;
                }

                // パンチ・ハイキック開始
                if input.punch {
                    self.state = AnimState::Punch;
                    self.current_frame = 0;
                    self.anim_timer = 0.0;
                    self.attack_has_hit = false;
                } else if input.kick {
                    self.state = AnimState::HighKick;
                    self.current_frame = 0;
                    self.anim_timer = 0.0;
                    self.attack_has_hit = false;
                }
            }
        }

        self.apply_physics(dt);

        // 3. アニメーション進行
        if self.is_attacking() {
            let frame_count = match self.state {
                AnimState::Punch => textures.punch.len(),
                AnimState::HighKick => textures.high_kick.len(),
                _ => 1,
            };

            self.anim_timer += dt;
            if self.anim_timer >= self.anim_interval {
                self.anim_timer -= self.anim_interval;
                self.current_frame += 1;

                if self.current_frame >= frame_count {
                    self.state = AnimState::Idle;
                    self.current_frame = 0;
                }
            }
        } else if self.state != AnimState::Guard {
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

            let frame_count = match self.state {
                AnimState::Idle => textures.idle.len(),
                AnimState::Walk => textures.walk.len(),
                _ => 1,
            };

            self.anim_timer += dt;
            while self.anim_timer >= self.anim_interval {
                self.anim_timer -= self.anim_interval;
                self.current_frame = (self.current_frame + 1) % frame_count;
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
        let tex = match self.state {
            AnimState::Idle => &textures.idle[self.current_frame],
            AnimState::Walk => &textures.walk[self.current_frame],
            AnimState::Punch => &textures.punch[self.current_frame],
            AnimState::HighKick => &textures.high_kick[self.current_frame],
            AnimState::Guard => &textures.guard, // hit_pose_1
            AnimState::Hit => &textures.hit,     // hit_pose_2
        };

        draw_texture_ex(
            tex,
            self.x,
            self.y,
            self.tint,
            DrawTextureParams {
                flip_x: self.facing_left,
                dest_size: Some(vec2(self.width, self.height)),
                ..Default::default()
            },
        );
    }
}

#[macroquad::main("2P Fighting Game")]
async fn main() {
    let bg_texture = load_texture("assets/bg.png").await.unwrap();
    let textures = FighterTextures::load().await;

    let initial_y = screen_height() * 0.75 - 128.0;
    // 左：自分（1P、右向き、通常色）
    let mut player1 = Fighter::new(150.0, initial_y, false, WHITE);
    // 右：敵（2P、左向き、少し赤みがかった色で区別）
    let mut player2 = Fighter::new(500.0, initial_y, true, Color::new(1.0, 0.75, 0.75, 1.0));
    // 乱数の初期化（毎回違う動きにする）
    rand::srand(macroquad::miniquad::date::now() as u64);
    let mut ai = Ai::new();
    let mut vs_cpu = true; // F1で 対CPU / 2人対戦 を切り替え

    loop {
        let dt = get_frame_time();
        if is_key_pressed(KeyCode::F1) {
            vs_cpu = !vs_cpu;
            ai = Ai::new();
        }
        // 1. それぞれの更新
        player1.update(dt, &textures, Input::from_keyboard(true));
        let input2 = if vs_cpu {
            ai.think(dt, &player2, &player1)
        } else {
            Input::from_keyboard(false)
        };
        player2.update(dt, &textures, input2);
        // 2. 攻撃の当たり判定チェック（自分 -> 敵）
        if !player1.attack_has_hit {
            if let Some(hitbox) = player1.get_attack_hitbox() {
                if hitbox.overlaps(&player2.get_hurtbox()) {
                    player2.take_hit(player1.facing_left);
                    player1.attack_has_hit = true;
                }
            }
        }
        // 3. 攻撃の当たり判定チェック（敵 -> 自分）
        if !player2.attack_has_hit {
            if let Some(hitbox) = player2.get_attack_hitbox() {
                if hitbox.overlaps(&player1.get_hurtbox()) {
                    player1.take_hit(player2.facing_left);
                    player2.attack_has_hit = true;
                }
            }
        }
        // 4. 描画
        clear_background(BLACK);
        draw_texture_ex(
            &bg_texture,
            0.0,
            0.0,
            WHITE,
            DrawTextureParams {
                dest_size: Some(vec2(screen_width(), screen_height())),
                ..Default::default()
            },
        );
        player1.draw(&textures);
        player2.draw(&textures);
        // 操作ガイド表示
        draw_text("1P (Left): A/D Move | Space Jump | W Punch | Q Kick | L-Shift Guard", 15.0, 25.0, 18.0, WHITE);
        let guide2 = if vs_cpu {
            "2P (Right): CPU | F1: 2P mode"
        } else {
            "2P (Right): Arrows Move/Jump | K Punch | L Kick | R-Shift Guard | F1: CPU mode"
        };
        draw_text(guide2, 15.0, 48.0, 18.0, LIGHTGRAY);
        next_frame().await
    }
}
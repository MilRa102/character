use std::sync::LazyLock;

use character_types::Emotion;
use cosmic::{
    Renderer, Theme,
    iced::{Color, Point, Rectangle, mouse},
    widget::{
        canvas::{self, Frame, Geometry, Path, Stroke},
        image::Handle,
    },
};

pub const ANIMATION_PHASES: u8 = 96;
pub const BLINK_PERIOD: u16 = 240;
const BLINK_DURATION: u16 = 7;

static CALM: LazyLock<Handle> =
    LazyLock::new(|| Handle::from_bytes(&include_bytes!("../assets/fen/fen_calm.png")[..]));
static NEW: LazyLock<Handle> =
    LazyLock::new(|| Handle::from_bytes(&include_bytes!("../assets/fen/fen_new.png")[..]));
static DONE: LazyLock<Handle> =
    LazyLock::new(|| Handle::from_bytes(&include_bytes!("../assets/fen/fen_done.png")[..]));
static REST: LazyLock<Handle> =
    LazyLock::new(|| Handle::from_bytes(&include_bytes!("../assets/fen/fen_rest.png")[..]));

pub fn calm() -> Handle {
    CALM.clone()
}

pub fn image(emotion: Emotion) -> Handle {
    match emotion {
        Emotion::Happy | Emotion::Proud => DONE.clone(),
        Emotion::Curious | Emotion::Confused => NEW.clone(),
        Emotion::Worried => CALM.clone(),
        Emotion::Sleepy => REST.clone(),
        Emotion::Alert => CALM.clone(),
    }
}

pub fn accent(emotion: Emotion) -> cosmic::iced::Color {
    match emotion {
        Emotion::Happy | Emotion::Proud => cosmic::iced::Color::from_rgb8(74, 224, 222),
        Emotion::Curious | Emotion::Confused => cosmic::iced::Color::from_rgb8(153, 135, 255),
        Emotion::Worried => cosmic::iced::Color::from_rgb8(255, 164, 91),
        Emotion::Sleepy => cosmic::iced::Color::from_rgb8(130, 165, 205),
        Emotion::Alert => cosmic::iced::Color::from_rgb8(255, 91, 87),
    }
}

pub fn breath_scale(phase: u8) -> f32 {
    1.0 + ((phase as f32 * std::f32::consts::TAU / ANIMATION_PHASES as f32).sin() + 1.0) * 0.005
}

fn blink_closure(phase: u16) -> Option<f32> {
    let start = BLINK_PERIOD - BLINK_DURATION;
    let elapsed = (phase % BLINK_PERIOD + BLINK_PERIOD - start) % BLINK_PERIOD;
    match elapsed {
        0 => Some(0.35),
        1 | 5 => Some(0.75),
        2..=4 => Some(1.0),
        6 => Some(0.1),
        _ => None,
    }
}

#[derive(Clone, Copy)]
struct Eye {
    center: Point,
    width: f32,
    height: f32,
}

pub struct Blink {
    pub emotion: Emotion,
    pub phase: u16,
}

impl<Message> canvas::Program<Message, Theme, Renderer> for Blink {
    type State = ();

    fn draw(
        &self,
        _state: &(),
        renderer: &Renderer,
        _theme: &Theme,
        bounds: Rectangle,
        _cursor: mouse::Cursor,
    ) -> Vec<Geometry> {
        let mut frame = Frame::new(renderer, bounds.size());
        let Some(closure) = blink_closure(self.phase) else {
            return vec![frame.into_geometry()];
        };
        let eyes = match self.emotion {
            Emotion::Curious | Emotion::Confused => [
                Eye {
                    center: Point::new(94.0, 63.0),
                    width: 19.0,
                    height: 13.0,
                },
                Eye {
                    center: Point::new(118.0, 54.0),
                    width: 14.0,
                    height: 11.0,
                },
            ],
            Emotion::Worried | Emotion::Alert => [
                Eye {
                    center: Point::new(74.0, 62.0),
                    width: 19.0,
                    height: 13.0,
                },
                Eye {
                    center: Point::new(95.0, 58.0),
                    width: 15.0,
                    height: 12.0,
                },
            ],
            Emotion::Happy | Emotion::Proud | Emotion::Sleepy => {
                return vec![frame.into_geometry()];
            }
        };

        for eye in eyes {
            let cover = Path::new(|path| {
                let left = Point::new(eye.center.x - eye.width / 2.0, eye.center.y);
                let right = Point::new(eye.center.x + eye.width / 2.0, eye.center.y);
                path.move_to(left);
                path.quadratic_curve_to(
                    Point::new(eye.center.x, eye.center.y - eye.height * 1.35),
                    right,
                );
                path.quadratic_curve_to(
                    Point::new(eye.center.x, eye.center.y + eye.height * 1.35),
                    left,
                );
                path.close();
            });
            frame.fill(
                &cover,
                Color {
                    a: closure,
                    ..Color::from_rgb8(79, 84, 101)
                },
            );
            let lid = Path::new(|path| {
                path.move_to(Point::new(eye.center.x - eye.width / 2.0, eye.center.y));
                path.quadratic_curve_to(
                    Point::new(eye.center.x, eye.center.y - eye.height * 0.35),
                    Point::new(eye.center.x + eye.width / 2.0, eye.center.y),
                );
            });
            frame.stroke(
                &lid,
                Stroke::default()
                    .with_color(Color {
                        a: closure,
                        ..Color::from_rgb8(35, 40, 54)
                    })
                    .with_width(1.8),
            );
        }

        vec![frame.into_geometry()]
    }
}

#[derive(Debug, Clone, Copy)]
pub enum MotionState {
    Listening,
    Thinking,
}

pub struct Motion {
    pub state: MotionState,
    pub phase: u8,
}

impl<Message> canvas::Program<Message, Theme, Renderer> for Motion {
    type State = ();

    fn draw(
        &self,
        _state: &(),
        renderer: &Renderer,
        _theme: &Theme,
        bounds: Rectangle,
        _cursor: mouse::Cursor,
    ) -> Vec<Geometry> {
        let mut frame = Frame::new(renderer, bounds.size());
        match self.state {
            MotionState::Listening => {
                for index in 0..3 {
                    let offset = 8.0 + index as f32 * 10.0;
                    let phase =
                        self.phase as f32 * std::f32::consts::TAU / 48.0 - index as f32 * 0.8;
                    let alpha = 0.2 + phase.sin().abs() * 0.55;
                    let stroke = Stroke::default()
                        .with_color(Color {
                            a: alpha,
                            ..Color::from_rgb8(71, 218, 228)
                        })
                        .with_width(1.6);

                    for (start_x, control_x, end_x) in [
                        (58.0 - offset, 39.0 - offset, 58.0 - offset),
                        (118.0 + offset, 137.0 + offset, 118.0 + offset),
                    ] {
                        let wave = Path::new(|path| {
                            path.move_to(Point::new(start_x, 38.0));
                            path.quadratic_curve_to(
                                Point::new(control_x, 79.0),
                                Point::new(end_x, 120.0),
                            );
                        });
                        frame.stroke(&wave, stroke);
                    }
                }
            }
            MotionState::Thinking => {
                for index in 0..3 {
                    let phase = (self.phase as usize + index * 5) % 16;
                    let alpha = if phase < 8 {
                        0.25 + phase as f32 * 0.09
                    } else {
                        0.25 + (15 - phase) as f32 * 0.09
                    };
                    frame.fill(
                        &Path::circle(Point::new(104.0 + index as f32 * 14.0, 20.0), 3.2),
                        Color {
                            a: alpha,
                            ..Color::from_rgb8(101, 218, 239)
                        },
                    );
                }
            }
        }

        vec![frame.into_geometry()]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn breathing_stays_subtle_and_loops_smoothly() {
        let scales: Vec<_> = (0..ANIMATION_PHASES).map(breath_scale).collect();
        assert!(scales.iter().all(|scale| (1.0..=1.01).contains(scale)));
        assert!((breath_scale(0) - breath_scale(ANIMATION_PHASES)).abs() < f32::EPSILON);
        assert!(scales.iter().any(|scale| *scale > 1.0));
        assert!((breath_scale(ANIMATION_PHASES - 1) - breath_scale(0)).abs() < 0.001);
    }

    #[test]
    fn blinking_is_brief_and_loops_every_eight_seconds() {
        assert_eq!(blink_closure(0), None);
        assert_eq!(blink_closure(BLINK_PERIOD - BLINK_DURATION), Some(0.35));
        assert_eq!(blink_closure(BLINK_PERIOD - 5), Some(1.0));
        assert_eq!(blink_closure(BLINK_PERIOD), None);
    }
}

//! Reports the small draws a game makes on its screens: what texture each reads and where it lands.
//! A frontend recognises the game's scenes from them, with no addresses of any one build of the game.

use super::*;

/// a draw of more vertices than this is never a piece of a 2D interface worth recognising.
const MOST_VERTICES: usize = 64;

/// the texture a draw reads: the PICA's format number, width and height. zeroes with NO_TEXTURE.
pub type SpriteTexture = (u32, u32, u32);

/// the texture of a draw that reads none.
pub const NO_TEXTURE: SpriteTexture = (u32::MAX, 0, 0);

/// a small draw on one of the screens.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Sprite {
    pub bottom: bool,
    pub texture: SpriteTexture,
    /// left, top, right, bottom as shares of the screen the player sees.
    pub span: [f32; 4],
}

/// small draws to leave out: on this screen, with this texture, and left, top, width and height within these.
#[derive(Debug, Clone, PartialEq)]
pub struct Hidden {
    pub bottom: bool,
    pub texture: SpriteTexture,
    pub at: [[f32; 2]; 4],
}

impl Hidden {
    fn matches(&self, sprite: &Sprite) -> bool {
        let [left, top, right, bottom] = sprite.span;
        let holds = |([low, high], value): (&[f32; 2], f32)| (*low..=*high).contains(&value);
        self.bottom == sprite.bottom && self.texture == sprite.texture && self.at.iter().zip([left, top, right - left, bottom - top]).all(holds)
    }
}

/// what becomes of a draw.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum Fate {
    Drawn,
    /// left out, as something the player is to see may lie under it.
    LeftOut,
    /// clears what it covers, as nothing was drawn there yet but what the last picture left.
    Clears,
}

/// which draws are reported.
#[derive(Debug, Clone, Default, PartialEq)]
pub enum Watch {
    #[default]
    Nothing,
    /// the ones reading one of these textures.
    Textures(Vec<SpriteTexture>),
    Everything,
}

#[derive(Default)]
pub(crate) struct Sprites {
    pub(crate) watch: Watch,
    /// the draws left out, and whether the bottom picture being made has anything else in it yet.
    pub(crate) hidden: Vec<Hidden>,
    /// nobody sees the bottom screen, and the draw at hand goes there. it is told of, and not drawn.
    pub(crate) unseen: bool,
    begun: bool,
    /// the draws of the pictures being made, top and bottom.
    drawn: [Vec<Sprite>; 2],
    /// the finished pictures, by the framebuffer each went to.
    pictures: Vec<(std::ops::Range<u32>, Vec<Sprite>)>,
}

impl Sprites {
    pub(crate) fn watch(&mut self, watch: Watch) {
        *self = Sprites { watch, hidden: std::mem::take(&mut self.hidden), ..Sprites::default() };
    }

    /// a finished picture was put in a framebuffer.
    pub(crate) fn finished(&mut self, bottom: bool, framebuffer: std::ops::Range<u32>) {
        if bottom {
            self.begun = false;
        }
        if self.watch == Watch::Nothing {
            return;
        }
        self.pictures.retain(|(old, _)| old.end <= framebuffer.start || framebuffer.end <= old.start);
        self.pictures.push((framebuffer, std::mem::take(&mut self.drawn[bottom as usize])));
    }

    pub(crate) fn of(&self, framebuffer: u32) -> &[Sprite] {
        self.pictures.iter().find(|(at, _)| at.contains(&framebuffer)).map_or(&[], |(_, sprites)| sprites)
    }

    fn wants(&self, registers: &[u32], vertices: usize) -> bool {
        if vertices > MOST_VERTICES || registers[REG_GEOSTAGE_CONFIG] & 0x3 == 2 {
            return false;
        }
        match &self.watch {
            Watch::Nothing => false,
            Watch::Textures(textures) => textures.contains(&texture(registers)),
            Watch::Everything => true,
        }
    }
}

fn texture(registers: &[u32]) -> SpriteTexture {
    if registers[REG_TEXTURE_CONFIG] & 1 == 0 {
        return NO_TEXTURE;
    }
    let size = registers[REG_TEXTURE0_DIMENSIONS];
    (registers[REG_TEXTURE0_FORMAT] & 0xF, (size >> 16) & 0x7FF, size & 0x7FF)
}

/// reports the draw the registers describe if it is watched for, and says whether to draw it. shaded gives its
/// vertices, and runs only for one that is watched.
pub(super) fn report(registers: &[u32], resources: &mut Resources, vertices: usize, shaded: impl FnOnce() -> Vec<Vertex>) -> Fate {
    let sprites = &mut resources.sprites;
    let wanted = sprites.wants(registers, vertices);
    let otherwise = if sprites.unseen { Fate::LeftOut } else { Fate::Drawn };
    if !wanted && sprites.hidden.is_empty() {
        return otherwise;
    }
    let Some(view) = viewport(registers) else { return otherwise };
    // the console holds its screens turned a quarter: 240 wide, and 400 or 320 high. Echoes draws
    // its maps twice as wide, to smooth them as it copies them down
    let bottom = match (view.2.round() as i32, view.3.round() as i32) {
        (240 | 480, 400) => false,
        (240, 320) => true,
        _ => return otherwise,
    };
    let span = if wanted { span(&shaded(), view) } else { None };
    if let Some(span) = span {
        let sprite = Sprite { bottom, texture: texture(registers), span };
        let hide = sprites.hidden.iter().any(|hidden| hidden.matches(&sprite));
        sprites.drawn[bottom as usize].push(sprite);
        if hide && !sprites.unseen {
            return if bottom && !sprites.begun { Fate::Clears } else { Fate::LeftOut };
        }
    }
    sprites.begun |= bottom && otherwise == Fate::Drawn;
    otherwise
}

/// the registers of a draw that clears what it covers to transparent black, whatever its texture has there.
pub(super) fn clearing(registers: &[u32]) -> Vec<u32> {
    let mut registers = registers.to_vec();
    // blending on, with zero for every factor, and all four channels written
    registers[REG_COLOR_OPERATION] = (registers[REG_COLOR_OPERATION] & !0xFF00) | 0x0100;
    registers[REG_BLEND_FUNC] = 0;
    registers[REG_DEPTH_COLOR_MASK] |= 0xF00;
    registers[REG_ALPHA_TEST] &= !1;
    registers
}

/// the box around the vertices, turned back to how the player holds the screen.
fn span(vertices: &[Vertex], view: (f32, f32, f32, f32)) -> Option<[f32; 4]> {
    let (x, y, width, height) = view;
    vertices.iter().filter_map(|vertex| to_screen(vertex, view)).fold(None, |span: Option<[f32; 4]>, at| {
        let (across, down) = (1.0 - (at.y - y) / height, 1.0 - (at.x - x) / width);
        let [left, top, right, bottom] = span.unwrap_or([across, down, across, down]);
        Some([left.min(across), top.min(down), right.max(across), bottom.max(down)])
    })
}

#[cfg(test)]
mod hidden_tests {
    use super::*;

    #[test]
    fn only_what_is_named_is_hidden() {
        let sheet = Hidden { bottom: true, texture: NO_TEXTURE, at: [[-0.03, 0.03], [0.58, 0.64], [0.97, 1.03], [0.13, 0.19]] };
        let sprite = Sprite { bottom: true, texture: NO_TEXTURE, span: [0.0, 0.617, 1.0, 0.783] };
        assert!(sheet.matches(&sprite));
        assert!(!sheet.matches(&Sprite { bottom: false, ..sprite }));
        assert!(!sheet.matches(&Sprite { texture: (4, 256, 128), ..sprite }));
        assert!(!sheet.matches(&Sprite { span: [0.0, 0.617, 1.0, 0.9], ..sprite }));
    }

    #[test]
    fn clearing_writes_nothing_but_zeros() {
        let mut registers = vec![0u32; 0x300];
        registers[REG_COLOR_OPERATION] = 0x00E4_0000;
        registers[REG_BLEND_FUNC] = 0x7676_0000;
        registers[REG_ALPHA_TEST] = 0x11;
        let cleared = clearing(&registers);
        assert_eq!((cleared[REG_COLOR_OPERATION], cleared[REG_BLEND_FUNC], cleared[REG_ALPHA_TEST]), (0x00E4_0100, 0, 0x10));
        assert_eq!(cleared[REG_DEPTH_COLOR_MASK] & 0xF00, 0xF00);
    }
}

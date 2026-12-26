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
    /// the draws of the pictures being made, top and bottom.
    drawn: [Vec<Sprite>; 2],
    /// the finished pictures, by the framebuffer each went to.
    pictures: Vec<(std::ops::Range<u32>, Vec<Sprite>)>,
}

impl Sprites {
    pub(crate) fn watch(&mut self, watch: Watch) {
        *self = Sprites { watch, ..Sprites::default() };
    }

    /// a finished picture was put in a framebuffer.
    pub(crate) fn finished(&mut self, bottom: bool, framebuffer: std::ops::Range<u32>) {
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

/// reports the draw the registers describe if it is watched for. shaded gives its vertices, and runs only then.
pub(super) fn report(registers: &[u32], resources: &mut Resources, vertices: usize, shaded: impl FnOnce() -> Vec<Vertex>) {
    if !resources.sprites.wants(registers, vertices) {
        return;
    }
    let Some(view) = viewport(registers) else { return };
    // the console holds its screens turned a quarter: 240 wide, and 400 or 320 high. Echoes draws
    // its maps twice as wide, to smooth them as it copies them down
    let bottom = match (view.2.round() as i32, view.3.round() as i32) {
        (240 | 480, 400) => false,
        (240, 320) => true,
        _ => return,
    };
    if let Some(span) = span(&shaded(), view) {
        resources.sprites.drawn[bottom as usize].push(Sprite { bottom, texture: texture(registers), span });
    }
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

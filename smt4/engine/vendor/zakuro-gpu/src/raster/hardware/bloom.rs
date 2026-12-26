//! The titles copy the lit scene into a padded texture, then halve it
//! three times. These overlapping transfers run on the CPU, which must
//! only see the real image. Rebuild the glow for each presentation sample
//! directly from its matching GPU copy, before the additive sprite draw.
use super::*;

#[derive(Default)]
pub(super) struct Bloom {
    pub chain: Option<Chain>,
    pub pipeline: Option<Compute>,
    pub images: [Option<Image>; 2],
}

#[derive(Clone, Copy)]
pub(super) struct Chain {
    source: usize,
    generation: u64,
    address: u32,
    width: u32,
}

impl Chain {
    pub fn start(source: usize, generation: u64, address: u32) -> Self {
        Self {
            source,
            generation,
            address,
            width: 512,
        }
    }

    pub fn next(self, t: &Transfer) -> Option<Self> {
        let n = self.width / 2;
        (n >= 64
            && t.input == self.address
            && t.input_width == self.width
            && (t.output_width, t.output_height) == (n, n)
            && t.copy == (n, n)
            && t.scale == (2, 2)
            && !t.flip
            && !t.input_linear
            && t.output_tiled
            && t.input_format == ColorFormat::Rgb565
            && t.output_format == ColorFormat::Rgb565)
            .then_some(Self {
                address: t.output,
                width: n,
                ..self
            })
    }

    pub fn matches(self, address: u32, format: u32, blend: u32) -> bool {
        self.width == 64 && address == self.address && format == 3 && blend == 0x1616_0000
    }
}

impl Hardware {
    pub(super) fn bloom_views(
        &mut self,
        chain: Chain,
        bound: &BoundTexture,
    ) -> Result<Option<[vk::ImageView; 2]>, String> {
        let surface = &self.surfaces[chain.source];
        if !surface.twinned || surface.twin_generation != chain.generation {
            return Ok(None);
        }
        let sources = [
            Some(self.surface_view(chain.source, true)),
            self.extra_view(chain.source),
        ];
        let key = Arc::as_ptr(&bound.texels) as *const u8 as usize;
        let Some(texture) = self.textures.get(&key) else {
            return Ok(None);
        };
        let original = texture.image.image;
        self.end_rendering();
        if self.bloom.pipeline.is_none() {
            let shader = include_bytes!("../../../shaders/bloom.comp.spv");
            self.bloom.pipeline =
                Some(self.compute(shader, &[vk::DescriptorType::STORAGE_IMAGE; 2], 48)?);
        }
        let pipe = self.bloom.pipeline.as_ref().unwrap();
        let pipeline = (pipe.layout, pipe.pipeline);
        let mut views = [vk::ImageView::null(); 2];
        for (i, src) in sources.into_iter().enumerate() {
            let Some(src) = src else {
                views[i] = views[0];
                continue;
            };
            if self.bloom.images[i].is_none() {
                let usage = vk::ImageUsageFlags::STORAGE
                    | vk::ImageUsageFlags::SAMPLED
                    | vk::ImageUsageFlags::TRANSFER_DST;
                self.bloom.images[i] =
                    Some(self.image(64, 64, COLOR_FORMAT, usage, vk::ImageAspectFlags::COLOR)?);
            }
            self.barrier();
            let output = self.bloom.images[i].as_ref().unwrap();
            // Only 60x50 texels are lit. Keep the guest padding for linear
            // samples crossing the edge, including the untouched bottom rows.
            let layers = vk::ImageSubresourceLayers::default()
                .aspect_mask(vk::ImageAspectFlags::COLOR)
                .layer_count(1);
            let region = vk::ImageCopy::default()
                .src_subresource(layers)
                .dst_subresource(layers)
                .extent(vk::Extent3D {
                    width: 64,
                    height: 64,
                    depth: 1,
                });
            // SAFETY: both level-zero images are RGBA8, 64 square, in GENERAL
            // with copy usage. The compute pass orders its writes after this.
            unsafe {
                self.device.cmd_copy_image(
                    self.commands,
                    original,
                    vk::ImageLayout::GENERAL,
                    output.image,
                    vk::ImageLayout::GENERAL,
                    &[region],
                );
            }
            self.unfenced = true;
            views[i] = output.view;
            let mut params = [0; 12];
            params[0] = self.scale as i32;
            self.dispatch_images(pipeline, (src, views[i]), params, (480, 400));
        }
        self.uploads = true;
        Ok(Some(views))
    }
}

#[test]
fn require_all_three_halvings_and_the_matching_additive_draw() {
    fn half(input: u32, output: u32, size: u32) -> Transfer {
        Transfer {
            input,
            output,
            input_width: size * 2,
            output_width: size,
            output_height: size,
            copy: (size, size),
            scale: (2, 2),
            flip: false,
            input_linear: false,
            output_tiled: true,
            input_format: ColorFormat::Rgb565,
            output_format: ColorFormat::Rgb565,
        }
    }

    for (a, b, c) in [(1, 1, 1), (1, 2, 3)] {
        let start = Chain::start(0, 1, a);
        let mid = start.next(&half(a, b, 256)).unwrap();
        assert!(mid.next(&half(b, c, 64)).is_none());
        assert!(mid.next(&half(4, c, 128)).is_none());
        assert!(mid
            .next(&Transfer {
                flip: true,
                ..half(b, c, 128)
            })
            .is_none());
        let end = mid
            .next(&half(b, c, 128))
            .unwrap()
            .next(&half(c, c, 64))
            .unwrap();
        assert!(end.matches(c, 3, 0x1616_0000));
        assert!(!end.matches(4, 3, 0x1616_0000));
        assert!(!end.matches(c, 0, 0x1616_0000));
        assert!(!end.matches(c, 3, 0x7676_0000));
        assert!(end.next(&half(c, c, 32)).is_none());
    }
}

//! Descriptors for the draws and dispatches recorded next: pushed, or written into sets from pools.
//!
//! Qualcomm's own driver (the Adreno 740's 0676.53) frees memory inside vkCmdPushDescriptorSetKHR and writes to it
//! later, which corrupts the heap until a game crashes. 3comp found that and writes sets on that driver. This does
//! the same behind the call the renderer already makes. It also serves GPUs without the extension.
//! ZAKURO_PUSH_DESCRIPTORS=1 or 0 overrides the choice.
use super::vk_error;
use ash::vk;
use std::{collections::HashMap, sync::Mutex};

/// The sets a pool holds, with descriptors for that many of the biggest set.
const SETS_PER_POOL: u32 = 1024;

pub(super) struct Push {
    device: ash::Device,
    push: Option<ash::khr::push_descriptor::Device>,
    sets: Mutex<Sets>,
}

#[derive(Default)]
struct Sets {
    /// By the pipeline layout they go with.
    layouts: HashMap<vk::PipelineLayout, vk::DescriptorSetLayout>,
    /// By the command buffer that uses their sets, as the GPU is done with one at a time.
    pools: HashMap<vk::CommandBuffer, Pools>,
}

#[derive(Default)]
struct Pools {
    all: Vec<vk::DescriptorPool>,
    /// The one sets come from. Those before it are full.
    current: usize,
}

pub(super) fn has(instance: &ash::Instance, physical: vk::PhysicalDevice) -> bool {
    // SAFETY: a query on a GPU of the instance
    let extensions = unsafe { instance.enumerate_device_extension_properties(physical) }.unwrap_or_default();
    extensions.iter().any(|e| e.extension_name_as_c_str() == Ok(ash::khr::push_descriptor::NAME))
}

fn works(instance: &ash::Instance, physical: vk::PhysicalDevice) -> bool {
    if !has(instance, physical) {
        return false;
    }
    if let Ok(value) = std::env::var("ZAKURO_PUSH_DESCRIPTORS") {
        return value != "0";
    }
    let mut driver = vk::PhysicalDeviceDriverProperties::default();
    let mut properties = vk::PhysicalDeviceProperties2::default().push_next(&mut driver);
    // SAFETY: the physical device came from this instance, which is Vulkan 1.3
    unsafe { instance.get_physical_device_properties2(physical, &mut properties) };
    driver.driver_id != vk::DriverId::QUALCOMM_PROPRIETARY
}

impl Push {
    pub fn new(instance: &ash::Instance, physical: vk::PhysicalDevice, device: &ash::Device) -> Self {
        let push = works(instance, physical).then(|| ash::khr::push_descriptor::Device::new(instance, device));
        if push.is_none() {
            log::info!("Descriptors are written into sets, as this driver does not push them safely");
        }
        Self { device: device.clone(), push, sets: Mutex::default() }
    }

    /// A set holds only what was written into it, so without pushes a draw has to write every binding it uses.
    pub fn keeps(&self) -> bool {
        self.push.is_some()
    }

    pub fn layout_flags(&self) -> vk::DescriptorSetLayoutCreateFlags {
        if self.push.is_some() {
            vk::DescriptorSetLayoutCreateFlags::PUSH_DESCRIPTOR_KHR
        } else {
            vk::DescriptorSetLayoutCreateFlags::empty()
        }
    }

    /// Call for every pipeline layout that descriptors go to.
    pub fn register(&self, layout: vk::PipelineLayout, set: vk::DescriptorSetLayout) {
        self.sets.lock().unwrap().layouts.insert(layout, set);
    }

    /// The command buffer is about to be recorded again, so the GPU is done with its sets.
    pub fn begin(&self, commands: vk::CommandBuffer) -> Result<(), String> {
        if let Some(pools) = self.sets.lock().unwrap().pools.get_mut(&commands) {
            for &pool in pools.all.iter().take(pools.current + 1) {
                // SAFETY: the batch that used the sets is done
                unsafe { self.device.reset_descriptor_pool(pool, vk::DescriptorPoolResetFlags::empty()) }
                    .map_err(vk_error("reset a descriptor pool"))?;
            }
            pools.current = 0;
        }
        Ok(())
    }

    /// # Safety
    /// As for vkCmdPushDescriptorSetKHR, on the thread that records.
    pub unsafe fn cmd_push_descriptor_set(
        &self,
        commands: vk::CommandBuffer,
        point: vk::PipelineBindPoint,
        layout: vk::PipelineLayout,
        number: u32,
        writes: &[vk::WriteDescriptorSet],
    ) {
        if let Some(push) = &self.push {
            push.cmd_push_descriptor_set(commands, point, layout, number, writes);
            return;
        }
        let mut sets = self.sets.lock().unwrap();
        let of = sets.layouts[&layout];
        let set = match sets.pools.entry(commands).or_default().allocate(&self.device, of) {
            Ok(set) => set,
            // The callers record on without a way to fail. Out of memory ends the game either way.
            Err(error) => panic!("{error}"),
        };
        let writes: Vec<_> = writes.iter().map(|write| write.dst_set(set)).collect();
        self.device.update_descriptor_sets(&writes, &[]);
        self.device.cmd_bind_descriptor_sets(commands, point, layout, number, &[set], &[]);
    }

    /// # Safety
    /// The GPU has to be done with everything.
    pub unsafe fn destroy(&self) {
        for pool in self.sets.lock().unwrap().pools.drain().flat_map(|(_, pools)| pools.all) {
            self.device.destroy_descriptor_pool(pool, None);
        }
    }
}

impl Pools {
    fn allocate(&mut self, device: &ash::Device, layout: vk::DescriptorSetLayout) -> Result<vk::DescriptorSet, String> {
        let layouts = [layout];
        loop {
            let fresh = self.current == self.all.len();
            if fresh {
                let sizes = [
                    (vk::DescriptorType::COMBINED_IMAGE_SAMPLER, 3),
                    (vk::DescriptorType::UNIFORM_BUFFER, 1),
                    (vk::DescriptorType::STORAGE_BUFFER, 5),
                    (vk::DescriptorType::STORAGE_IMAGE, 4),
                    (vk::DescriptorType::SAMPLED_IMAGE, 4),
                ]
                .map(|(kind, count)| vk::DescriptorPoolSize::default().ty(kind).descriptor_count(count * SETS_PER_POOL));
                let info = vk::DescriptorPoolCreateInfo::default().max_sets(SETS_PER_POOL).pool_sizes(&sizes);
                // SAFETY: a valid create info
                self.all.push(unsafe { device.create_descriptor_pool(&info, None) }.map_err(vk_error("create a descriptor pool"))?);
            }
            let info = vk::DescriptorSetAllocateInfo::default().descriptor_pool(self.all[self.current]).set_layouts(&layouts);
            // SAFETY: the pool is ours and the lock is held
            match unsafe { device.allocate_descriptor_sets(&info) } {
                Ok(sets) => return Ok(sets[0]),
                Err(vk::Result::ERROR_OUT_OF_POOL_MEMORY | vk::Result::ERROR_FRAGMENTED_POOL) if !fresh => self.current += 1,
                Err(error) => return Err(vk_error("allocate a descriptor set")(error)),
            }
        }
    }
}

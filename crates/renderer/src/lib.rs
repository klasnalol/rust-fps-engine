/// Backend policy shared by the editor and game client.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GraphicsBackend {
    Vulkan,
    Dx12,
    Automatic,
}

impl GraphicsBackend {
    pub fn preferred_for_current_platform() -> Self {
        if cfg!(target_os = "windows") {
            Self::Dx12
        } else {
            Self::Vulkan
        }
    }

    pub fn wgpu_backends(self) -> wgpu::Backends {
        match self {
            Self::Vulkan => wgpu::Backends::VULKAN,
            Self::Dx12 => wgpu::Backends::DX12,
            Self::Automatic => wgpu::Backends::all(),
        }
    }
}

//! D3D11 compute pipeline. All inputs are pixel buffers and geometry.
//! No Explorer handles, window state, or desktop capture are needed here.
use super::{bitmap::Bitmap, tiles::Tiles};
use crate::layout::{Grid, Point};
use std::mem::size_of;
use windows::{
    core::{s, Error, Result},
    Win32::{
        Foundation::*,
        Graphics::{Direct3D::*, Direct3D11::*, Dxgi::Common::*},
    },
};

// Keep this layout in sync with the two registers in liquid.hlsl.
#[repr(C)]
struct Parameters {
    resolution: [f32; 2],
    cursor: [f32; 2],
    progress: f32,
    scale: f32,
    strength: f32,
    padding: f32,
}
const _: () = assert!(size_of::<Parameters>() == 32);

pub(super) struct Pipeline {
    strength: f32,
    device: ID3D11Device,
    ctx: ID3D11DeviceContext,
    shader: ID3D11ComputeShader,
    params: ID3D11Buffer,
    sampler: ID3D11SamplerState,
}

pub(super) struct Frame {
    grid: Grid,
    inputs: [Option<ID3D11ShaderResourceView>; 3],
    output: ID3D11Texture2D,
    uav: Option<ID3D11UnorderedAccessView>,
    readback: ID3D11Texture2D,
}

impl Frame {
    pub(super) fn background(&self) -> Result<ID3D11Resource> {
        let view = self.inputs[0].as_ref().ok_or_else(|| Error::from(E_FAIL))?;
        unsafe { view.GetResource() }
    }
}

unsafe fn compile() -> Result<ID3DBlob> {
    let code = include_bytes!("liquid.hlsl");
    let mut shader = None;
    let mut errors = None;
    if let Err(e) = Fxc::D3DCompile(
        code.as_ptr().cast(),
        code.len(),
        None,
        None,
        None,
        s!("main"),
        s!("cs_5_0"),
        0,
        0,
        &mut shader,
        Some(&mut errors),
    ) {
        if let Some(log) = errors {
            let text =
                std::slice::from_raw_parts(log.GetBufferPointer().cast(), log.GetBufferSize());
            eprintln!("{}", String::from_utf8_lossy(text));
        }
        return Err(e);
    }
    shader.ok_or_else(|| Error::from(E_FAIL))
}
impl Pipeline {
    pub(super) unsafe fn new(alpha: u8) -> Result<Self> {
        let mut dev = None;
        let mut ctx = None;
        D3D11CreateDevice(
            None,
            D3D_DRIVER_TYPE_HARDWARE,
            HMODULE::default(),
            D3D11_CREATE_DEVICE_BGRA_SUPPORT,
            Some(&[D3D_FEATURE_LEVEL_11_0]),
            D3D11_SDK_VERSION,
            Some(&mut dev),
            None,
            Some(&mut ctx),
        )?;
        let device = dev.ok_or_else(|| Error::from(E_FAIL))?;
        let blob = compile()?;
        let mut shader = None;
        device.CreateComputeShader(
            std::slice::from_raw_parts(blob.GetBufferPointer().cast(), blob.GetBufferSize()),
            None,
            Some(&mut shader),
        )?;
        let mut params = None;
        device.CreateBuffer(
            &D3D11_BUFFER_DESC {
                ByteWidth: size_of::<Parameters>() as u32,
                BindFlags: D3D11_BIND_CONSTANT_BUFFER.0 as _,
                ..Default::default()
            },
            None,
            Some(&mut params),
        )?;
        let mut sampler = None;
        device.CreateSamplerState(
            &D3D11_SAMPLER_DESC {
                Filter: D3D11_FILTER_MIN_MAG_MIP_LINEAR,
                AddressU: D3D11_TEXTURE_ADDRESS_CLAMP,
                AddressV: D3D11_TEXTURE_ADDRESS_CLAMP,
                AddressW: D3D11_TEXTURE_ADDRESS_CLAMP,
                MaxLOD: 1.,
                MaxAnisotropy: 1,
                ComparisonFunc: D3D11_COMPARISON_NEVER,
                ..Default::default()
            },
            Some(&mut sampler),
        )?;
        Ok(Self {
            strength: f32::from(alpha) / 214.,
            device,
            ctx: ctx.ok_or_else(|| Error::from(E_FAIL))?,
            shader: shader.ok_or_else(|| Error::from(E_FAIL))?,
            params: params.ok_or_else(|| Error::from(E_FAIL))?,
            sampler: sampler.ok_or_else(|| Error::from(E_FAIL))?,
        })
    }
    unsafe fn texture(
        &self,
        w: u32,
        h: u32,
        format: DXGI_FORMAT,
        bind: D3D11_BIND_FLAG,
        data: Option<&[u32]>,
    ) -> Result<ID3D11Texture2D> {
        let read = bind.0 == 0;
        if data.is_some_and(|values| values.len() != w as usize * h as usize) {
            return Err(Error::from(E_INVALIDARG));
        }
        let init = data.map(|p| D3D11_SUBRESOURCE_DATA {
            pSysMem: p.as_ptr().cast(),
            SysMemPitch: w * 4,
            SysMemSlicePitch: 0,
        });
        let mut out = None;
        self.device.CreateTexture2D(
            &D3D11_TEXTURE2D_DESC {
                Width: w,
                Height: h,
                MipLevels: 1,
                ArraySize: 1,
                Format: format,
                SampleDesc: DXGI_SAMPLE_DESC {
                    Count: 1,
                    Quality: 0,
                },
                Usage: if read {
                    D3D11_USAGE_STAGING
                } else {
                    D3D11_USAGE_DEFAULT
                },
                CPUAccessFlags: if read {
                    D3D11_CPU_ACCESS_READ.0 as _
                } else {
                    0
                },
                BindFlags: bind.0 as _,
                ..Default::default()
            },
            init.as_ref().map(|p| p as *const _),
            Some(&mut out),
        )?;
        out.ok_or_else(|| Error::from(E_FAIL))
    }
    unsafe fn input(
        &self,
        w: u32,
        h: u32,
        fmt: DXGI_FORMAT,
        src: &[u32],
    ) -> Result<Option<ID3D11ShaderResourceView>> {
        let tex = self.texture(w, h, fmt, D3D11_BIND_SHADER_RESOURCE, Some(src))?;
        let mut view = None;
        self.device
            .CreateShaderResourceView(&tex, None, Some(&mut view))?;
        Ok(view)
    }

    pub(super) unsafe fn prepare(
        &self,
        grid: Grid,
        scene: &[u32],
        icons: &[u32],
        tiles: &Tiles,
    ) -> Result<Frame> {
        let (w, h) = (grid.width as u32, grid.height as u32);
        let output = self.texture(
            w,
            h,
            DXGI_FORMAT_R32_UINT,
            D3D11_BIND_UNORDERED_ACCESS,
            None,
        )?;
        let mut uav = None;
        self.device
            .CreateUnorderedAccessView(&output, None, Some(&mut uav))?;
        let readback = self.texture(w, h, DXGI_FORMAT_R32_UINT, D3D11_BIND_FLAG(0), None)?;

        let mut frame = Frame {
            grid,
            inputs: [None, None, None],
            output,
            uav,
            readback,
        };
        frame.inputs[0] = self.input(w, h, DXGI_FORMAT_B8G8R8A8_UNORM, scene)?;
        self.update(&mut frame, icons, tiles)?;
        Ok(frame)
    }

    pub(super) unsafe fn update(
        &self,
        frame: &mut Frame,
        icons: &[u32],
        tiles: &Tiles,
    ) -> Result<()> {
        let grid = frame.grid;
        let layer = self.input(
            grid.width as u32,
            grid.height as u32,
            DXGI_FORMAT_B8G8R8A8_UNORM,
            icons,
        )?;
        let centers = self.input(
            tiles.width,
            tiles.height,
            DXGI_FORMAT_R32_UINT,
            &tiles.centers,
        )?;
        frame.inputs[1] = layer;
        frame.inputs[2] = centers;
        Ok(())
    }

    pub(super) unsafe fn draw(
        &self,
        frame: &Frame,
        target: &mut Bitmap,
        progress: f32,
        mouse: Point,
    ) -> Result<()> {
        let (w, h) = (frame.grid.width as u32, frame.grid.height as u32);
        let params = Parameters {
            resolution: [w as f32, h as f32],
            cursor: [mouse.0 as f32, mouse.1 as f32],
            progress,
            scale: frame.grid.dpi as f32 / 96.,
            strength: self.strength,
            padding: 0.,
        };
        let context = &self.ctx;
        context.UpdateSubresource(
            &self.params,
            0,
            None,
            std::ptr::addr_of!(params).cast(),
            0,
            0,
        );
        context.CSSetShader(&self.shader, None);
        context.CSSetConstantBuffers(0, Some(&[Some(self.params.clone())]));
        context.CSSetSamplers(0, Some(&[Some(self.sampler.clone())]));
        context.CSSetShaderResources(0, Some(&frame.inputs));
        context.CSSetUnorderedAccessViews(0, 1, Some(&frame.uav), None);
        context.Dispatch(w.div_ceil(16), h.div_ceil(16), 1);
        context.ClearState();
        context.CopyResource(&frame.readback, &frame.output);

        self.read_pixels(frame, target)
    }

    // D3D rows may include padding. GDI expects tightly packed, top-down BGRA.
    unsafe fn read_pixels(&self, frame: &Frame, target: &mut Bitmap) -> Result<()> {
        let pixels = target.pixels();
        let width = frame.grid.width as usize;
        if pixels.len() != width * frame.grid.height as usize {
            return Err(Error::from(E_INVALIDARG));
        }
        let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
        self.ctx
            .Map(&frame.readback, 0, D3D11_MAP_READ, 0, Some(&mut mapped))?;
        for (row, dst) in pixels.chunks_exact_mut(width).enumerate() {
            let src = mapped
                .pData
                .cast::<u8>()
                .add(row * mapped.RowPitch as usize);
            std::ptr::copy_nonoverlapping(src, dst.as_mut_ptr().cast(), width * 4);
        }
        self.ctx.Unmap(&frame.readback, 0);
        Ok(())
    }
}

#[test]
fn shader_compiles() {
    unsafe {
        compile().expect("liquid.hlsl must compile as cs_5_0");
    }
}

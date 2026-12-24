import { loadImage } from './colorExtract';

const WORK_TEXTURE_SIZE = 160;
const TARGET_FPS = 30;
const FRAME_INTERVAL_MS = 1000 / TARGET_FPS;
const FRAME_EPSILON_MS = 2;

const BLIT_VERTEX_SOURCE = `
  attribute vec2 a_vertexPos;
  attribute vec2 a_textureUv;
  varying vec2 v_uv;
  void main() {
    gl_Position = vec4(a_vertexPos, 0.0, 1.0);
    v_uv = a_textureUv;
  }
`;

const GAUSSIAN_FRAGMENT_SOURCE = `
  precision highp float;
  uniform sampler2D u_coverTex;
  uniform vec2 u_blurAxis;
  uniform float u_spread;
  varying vec2 v_uv;
  void main() {
    vec2 offset = u_blurAxis * u_spread;
    vec4 sum = texture2D(u_coverTex, v_uv) * 0.227027;
    sum += texture2D(u_coverTex, v_uv + offset * 1.384615) * 0.316216;
    sum += texture2D(u_coverTex, v_uv - offset * 1.384615) * 0.316216;
    sum += texture2D(u_coverTex, v_uv + offset * 3.230769) * 0.070270;
    sum += texture2D(u_coverTex, v_uv - offset * 3.230769) * 0.070270;
    gl_FragColor = sum;
  }
`;

// Original swirl-and-ripple color wash. Samples blurred cover color fields,
// bends them around the centre, crossfades cover changes, and grades output.
const VEIL_FRAGMENT_SOURCE = `
  precision highp float;
  uniform sampler2D u_coverA;
  uniform sampler2D u_coverB;
  uniform float u_mix;
  uniform float u_clock;
  uniform float u_swirl;
  uniform float u_chroma;
  uniform float u_zoom;
  uniform float u_noise;
  uniform vec3 u_tintColor;
  uniform float u_tintMix;
  uniform vec2 u_canvasSize;
  varying vec2 v_uv;

  float gentleNoise(vec2 p) {
    vec3 p3 = fract(vec3(p.xyx) * 0.1031);
    p3 += dot(p3, p3.yzx + 33.33);
    return fract((p3.x + p3.y) * p3.z);
  }

  void main() {
    vec2 p = v_uv - 0.5;
    float t = u_clock * 0.42;
    float dist = length(p);
    float angle = atan(p.y, p.x);
    float swirl = (0.5 + 0.16 * sin(t * 0.8 + dist * 5.5)) * exp(-dist * 1.55) * u_swirl;
    angle += swirl;
    vec2 q = vec2(cos(angle), sin(angle)) * dist;
    float breath = 0.022 + 0.012 * sin(t * 0.6);
    q.x += breath * sin(q.y * 8.0 + t * 1.2 + q.x * 4.0);
    q.y += breath * cos(q.x * 7.0 - t * 1.05 + q.y * 3.5);
    vec2 uv = 0.5 + q / u_zoom;
    uv = clamp(uv, 0.002, 0.998);

    vec4 a = texture2D(u_coverA, uv);
    vec4 b = texture2D(u_coverB, uv);
    vec4 color = mix(a, b, smoothstep(0.0, 1.0, u_mix));

    float luma = dot(color.rgb, vec3(0.299, 0.587, 0.114));
    color.rgb = mix(vec3(luma), color.rgb, u_chroma);

    float band = sin((p.x * cos(t * 0.25) + p.y * sin(t * 0.25)) * 7.0 + t * 0.9);
    float bandWeight = smoothstep(0.45, 0.98, band) * 0.035;
    color.rgb += vec3(0.38, 0.48, 1.0) * bandWeight;
    color.rgb = mix(color.rgb, u_tintColor, (1.0 - smoothstep(0.0, 0.55, luma)) * u_tintMix);

    float vignette = 1.0 - dot(p, p) * 0.52;
    color.rgb *= max(0.58, vignette);

    vec2 pixel = floor(v_uv * u_canvasSize);
    float grain = (gentleNoise(pixel + floor(u_clock * 30.0)) - 0.5) * u_noise;
    color.rgb += grain;
    gl_FragColor = vec4(color.rgb, 1.0);
  }
`;

interface RenderTarget {
  framebuffer: WebGLFramebuffer;
  texture: WebGLTexture;
}

export interface VeilTuning {
  swirl?: number;
  smoothPasses?: number;
  clockSpeed?: number;
  fadeMs?: number;
  chroma?: number;
  tint?: [number, number, number];
  tintStrength?: number;
  grain?: number;
  zoom?: number;
}

export class CoverVeilEngine {
  private readonly context: WebGLRenderingContext;
  private readonly smoothShader: WebGLProgram;
  private readonly veilShader: WebGLProgram;
  private readonly cornerBuffer: WebGLBuffer;
  private readonly uploadTexture: WebGLTexture;
  private readonly pingTarget: RenderTarget;
  private readonly pongTarget: RenderTarget;
  private readonly coverTargets: [RenderTarget, RenderTarget];
  private coverSlot = 0;
  private priorSlot = 0;
  private ready = false;
  private fading = false;
  private fadeStartedAt = 0;
  private fadeMs = 1000;
  private loadToken = 0;
  private frameId: number | null = null;
  private running = false;
  private previousFrameAt = 0;
  private elapsed = 0;

  private swirl: number;
  private smoothPasses: number;
  private clockSpeed: number;
  private chroma: number;
  private tintColor: [number, number, number];
  private tintStrength: number;
  private grain: number;
  private zoom: number;

  private readonly locations: {
    smooth: { map: WebGLUniformLocation | null; step: WebGLUniformLocation | null; radius: WebGLUniformLocation | null };
    veil: Record<string, WebGLUniformLocation | null>;
  };

  constructor(private readonly canvas: HTMLCanvasElement, tuning: VeilTuning = {}) {
    const context = canvas.getContext('webgl', {
      alpha: false,
      antialias: false,
      depth: false,
      stencil: false,
      preserveDrawingBuffer: true,
      powerPreference: 'default'
    });
    if (!context) throw new Error('WebGL not supported');
    this.context = context;

    this.swirl = tuning.swirl ?? 1.0;
    this.smoothPasses = Math.max(1, Math.min(tuning.smoothPasses ?? 3, 6));
    this.clockSpeed = tuning.clockSpeed ?? 1.0;
    this.fadeMs = tuning.fadeMs ?? 1000;
    this.chroma = tuning.chroma ?? 1.3;
    this.tintColor = tuning.tint ?? [0.08, 0.12, 0.22];
    this.tintStrength = tuning.tintStrength ?? 0.1;
    this.grain = tuning.grain ?? 0.008;
    this.zoom = tuning.zoom ?? 1.18;

    this.smoothShader = this.linkShaderPair(BLIT_VERTEX_SOURCE, GAUSSIAN_FRAGMENT_SOURCE);
    this.veilShader = this.linkShaderPair(BLIT_VERTEX_SOURCE, VEIL_FRAGMENT_SOURCE);
    this.locations = {
      smooth: {
        map: context.getUniformLocation(this.smoothShader, 'u_coverTex'),
        step: context.getUniformLocation(this.smoothShader, 'u_blurAxis'),
        radius: context.getUniformLocation(this.smoothShader, 'u_spread')
      },
      veil: {
        current: context.getUniformLocation(this.veilShader, 'u_coverA'),
        next: context.getUniformLocation(this.veilShader, 'u_coverB'),
        transition: context.getUniformLocation(this.veilShader, 'u_mix'),
        time: context.getUniformLocation(this.veilShader, 'u_clock'),
        intensity: context.getUniformLocation(this.veilShader, 'u_swirl'),
        saturation: context.getUniformLocation(this.veilShader, 'u_chroma'),
        scale: context.getUniformLocation(this.veilShader, 'u_zoom'),
        grain: context.getUniformLocation(this.veilShader, 'u_noise'),
        tint: context.getUniformLocation(this.veilShader, 'u_tintColor'),
        tintIntensity: context.getUniformLocation(this.veilShader, 'u_tintMix'),
        resolution: context.getUniformLocation(this.veilShader, 'u_canvasSize')
      }
    };

    // Positions and UVs share one packed buffer: 4 floats per vertex.
    this.cornerBuffer = this.makeStaticBuffer(new Float32Array([
      -1, -1, 0, 0,
      1, -1, 1, 0,
      -1, 1, 0, 1,
      -1, 1, 0, 1,
      1, -1, 1, 0,
      1, 1, 1, 1
    ]));
    this.uploadTexture = this.makeTexture();
    this.pingTarget = this.makeTarget(WORK_TEXTURE_SIZE, WORK_TEXTURE_SIZE);
    this.pongTarget = this.makeTarget(WORK_TEXTURE_SIZE, WORK_TEXTURE_SIZE);
    this.coverTargets = [
      this.makeTarget(WORK_TEXTURE_SIZE, WORK_TEXTURE_SIZE),
      this.makeTarget(WORK_TEXTURE_SIZE, WORK_TEXTURE_SIZE)
    ];
  }

  private makeTexture(): WebGLTexture {
    const gl = this.context;
    const texture = gl.createTexture();
    if (!texture) throw new Error('Failed to create texture');
    gl.bindTexture(gl.TEXTURE_2D, texture);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_S, gl.CLAMP_TO_EDGE);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_T, gl.CLAMP_TO_EDGE);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MIN_FILTER, gl.LINEAR);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MAG_FILTER, gl.LINEAR);
    return texture;
  }

  private makeTarget(width: number, height: number): RenderTarget {
    const gl = this.context;
    const texture = this.makeTexture();
    gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA, width, height, 0, gl.RGBA, gl.UNSIGNED_BYTE, null);
    const framebuffer = gl.createFramebuffer();
    if (!framebuffer) throw new Error('Failed to create framebuffer');
    gl.bindFramebuffer(gl.FRAMEBUFFER, framebuffer);
    gl.framebufferTexture2D(gl.FRAMEBUFFER, gl.COLOR_ATTACHMENT0, gl.TEXTURE_2D, texture, 0);
    gl.bindFramebuffer(gl.FRAMEBUFFER, null);
    return { framebuffer, texture };
  }

  private releaseTarget(target: RenderTarget) {
    this.context.deleteFramebuffer(target.framebuffer);
    this.context.deleteTexture(target.texture);
  }

  private makeStaticBuffer(data: Float32Array): WebGLBuffer {
    const gl = this.context;
    const buffer = gl.createBuffer();
    if (!buffer) throw new Error('Failed to create buffer');
    gl.bindBuffer(gl.ARRAY_BUFFER, buffer);
    gl.bufferData(gl.ARRAY_BUFFER, data, gl.STATIC_DRAW);
    return buffer;
  }

  private compileStage(kind: number, source: string): WebGLShader {
    const gl = this.context;
    const shader = gl.createShader(kind);
    if (!shader) throw new Error('Failed to create shader');
    gl.shaderSource(shader, source);
    gl.compileShader(shader);
    if (!gl.getShaderParameter(shader, gl.COMPILE_STATUS)) {
      const message = gl.getShaderInfoLog(shader);
      gl.deleteShader(shader);
      throw new Error(`Shader compile error: ${message}`);
    }
    return shader;
  }

  private linkShaderPair(vertexSource: string, fragmentSource: string): WebGLProgram {
    const gl = this.context;
    const vertex = this.compileStage(gl.VERTEX_SHADER, vertexSource);
    const fragment = this.compileStage(gl.FRAGMENT_SHADER, fragmentSource);
    const program = gl.createProgram();
    if (!program) throw new Error('Failed to create program');
    gl.attachShader(program, vertex);
    gl.attachShader(program, fragment);
    gl.bindAttribLocation(program, 0, 'a_vertexPos');
    gl.bindAttribLocation(program, 1, 'a_textureUv');
    gl.linkProgram(program);
    if (!gl.getProgramParameter(program, gl.LINK_STATUS)) {
      const message = gl.getProgramInfoLog(program);
      gl.deleteProgram(program);
      throw new Error(`Program link error: ${message}`);
    }
    gl.detachShader(program, vertex);
    gl.detachShader(program, fragment);
    gl.deleteShader(vertex);
    gl.deleteShader(fragment);
    return program;
  }

  private bindPackedQuad() {
    const gl = this.context;
    gl.bindBuffer(gl.ARRAY_BUFFER, this.cornerBuffer);
    gl.enableVertexAttribArray(0);
    gl.vertexAttribPointer(0, 2, gl.FLOAT, false, 16, 0);
    gl.enableVertexAttribArray(1);
    gl.vertexAttribPointer(1, 2, gl.FLOAT, false, 16, 8);
  }

  private runPass(options: {
    destination: RenderTarget | null;
    texture: WebGLTexture;
    program: WebGLProgram;
    configure: () => void;
  }) {
    const gl = this.context;
    gl.bindFramebuffer(gl.FRAMEBUFFER, options.destination ? options.destination.framebuffer : null);
    gl.viewport(
      0,
      0,
      options.destination ? WORK_TEXTURE_SIZE : Math.max(1, this.canvas.width),
      options.destination ? WORK_TEXTURE_SIZE : Math.max(1, this.canvas.height)
    );
    gl.useProgram(options.program);
    this.bindPackedQuad();
    gl.activeTexture(gl.TEXTURE0);
    gl.bindTexture(gl.TEXTURE_2D, options.texture);
    options.configure();
    gl.drawArrays(gl.TRIANGLES, 0, 6);
  }

  private bakeBlurredCover(destination: RenderTarget) {
    const gl = this.context;
    gl.activeTexture(gl.TEXTURE0);
    gl.bindTexture(gl.TEXTURE_2D, this.uploadTexture);
    this.runPass({
      destination: this.pingTarget,
      texture: this.uploadTexture,
      program: this.smoothShader,
      configure: () => {
        gl.uniform1i(this.locations.smooth.map, 0);
        gl.uniform2f(this.locations.smooth.step, 1 / WORK_TEXTURE_SIZE, 0);
        gl.uniform1f(this.locations.smooth.radius, 1);
      }
    });

    let source = this.pingTarget;
    for (let pass = 0; pass < this.smoothPasses; pass++) {
      const target = source === this.pingTarget ? this.pongTarget : this.pingTarget;
      this.runPass({
        destination: target,
        texture: source.texture,
        program: this.smoothShader,
        configure: () => {
          gl.uniform1i(this.locations.smooth.map, 0);
          gl.uniform2f(this.locations.smooth.step, 0, 1 / WORK_TEXTURE_SIZE);
          gl.uniform1f(this.locations.smooth.radius, 1 + pass * 0.2);
        }
      });
      source = target;
    }

    this.runPass({
      destination,
      texture: source.texture,
      program: this.smoothShader,
      configure: () => {
        gl.uniform1i(this.locations.smooth.map, 0);
        gl.uniform2f(this.locations.smooth.step, 1 / WORK_TEXTURE_SIZE, 0);
        gl.uniform1f(this.locations.smooth.radius, 1.2);
      }
    });
    gl.bindTexture(gl.TEXTURE_2D, null);
    gl.bindFramebuffer(gl.FRAMEBUFFER, null);
  }

  public async loadImage(src: string): Promise<void> {
    if (!src) return;
    const requestId = ++this.loadToken;
    const image = await loadImage(src);
    if (!image) throw new Error(`Failed to load image: ${src}`);
    if (requestId !== this.loadToken) return;

    const gl = this.context;
    gl.bindTexture(gl.TEXTURE_2D, this.uploadTexture);
    gl.pixelStorei(gl.UNPACK_FLIP_Y_WEBGL, 0);
    gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA, gl.RGBA, gl.UNSIGNED_BYTE, image);
    gl.bindTexture(gl.TEXTURE_2D, null);

    if (!this.ready) {
      this.bakeBlurredCover(this.coverTargets[0]);
      this.coverSlot = 0;
      this.priorSlot = 0;
      this.ready = true;
      this.fading = false;
      this.paintFrame();
      return;
    }

    const incoming = 1 - this.coverSlot;
    this.priorSlot = this.coverSlot;
    this.bakeBlurredCover(this.coverTargets[incoming]);
    this.coverSlot = incoming;
    this.fading = true;
    this.fadeStartedAt = performance.now();
    this.paintFrame();
  }

  public start() {
    if (this.running) return;
    this.running = true;
    this.previousFrameAt = performance.now();
    this.frameId = requestAnimationFrame(this.tick);
  }

  public stop() {
    this.running = false;
    if (this.frameId !== null) cancelAnimationFrame(this.frameId);
    this.frameId = null;
  }

  private readonly tick = (timestamp: number) => {
    if (!this.running) return;
    if (typeof document !== 'undefined' && document.hidden) {
      this.frameId = null;
      return;
    }
    this.frameId = requestAnimationFrame(this.tick);
    if (timestamp - this.previousFrameAt < FRAME_INTERVAL_MS - FRAME_EPSILON_MS) return;
    const step = Math.min((timestamp - this.previousFrameAt) / 1000, 0.1);
    this.previousFrameAt = timestamp;
    this.elapsed += step * this.clockSpeed;
    this.paintFrame(timestamp);
  };

  public resize() {
    if (this.ready) this.paintFrame();
  }

  public renderImmediate() {
    if (this.ready) this.paintFrame();
  }

  private paintFrame(timestamp: number = performance.now()) {
    if (!this.ready) return;
    const gl = this.context;
    const width = Math.max(1, this.canvas.width);
    const height = Math.max(1, this.canvas.height);
    let blend = 1;
    if (this.fading) {
      blend = Math.min(1, (timestamp - this.fadeStartedAt) / this.fadeMs);
      if (blend >= 1) this.fading = false;
    }

    gl.bindFramebuffer(gl.FRAMEBUFFER, null);
    gl.viewport(0, 0, width, height);
    gl.useProgram(this.veilShader);
    this.bindPackedQuad();
    gl.activeTexture(gl.TEXTURE0);
    gl.bindTexture(gl.TEXTURE_2D, this.coverTargets[this.priorSlot].texture);
    gl.uniform1i(this.locations.veil.current, 0);
    gl.activeTexture(gl.TEXTURE1);
    gl.bindTexture(gl.TEXTURE_2D, this.coverTargets[this.coverSlot].texture);
    gl.uniform1i(this.locations.veil.next, 1);
    gl.uniform1f(this.locations.veil.transition, blend);
    gl.uniform1f(this.locations.veil.time, this.elapsed);
    gl.uniform1f(this.locations.veil.intensity, this.swirl);
    gl.uniform1f(this.locations.veil.saturation, this.chroma);
    gl.uniform1f(this.locations.veil.scale, this.zoom);
    gl.uniform1f(this.locations.veil.grain, this.grain);
    gl.uniform3fv(this.locations.veil.tint, this.tintColor);
    gl.uniform1f(this.locations.veil.tintIntensity, this.tintStrength);
    gl.uniform2f(this.locations.veil.resolution, width, height);
    gl.drawArrays(gl.TRIANGLES, 0, 6);
    gl.activeTexture(gl.TEXTURE1);
    gl.bindTexture(gl.TEXTURE_2D, null);
    gl.activeTexture(gl.TEXTURE0);
    gl.bindTexture(gl.TEXTURE_2D, null);
  }

  public dispose() {
    this.stop();
    const gl = this.context;
    gl.deleteProgram(this.smoothShader);
    gl.deleteProgram(this.veilShader);
    gl.deleteBuffer(this.cornerBuffer);
    gl.deleteTexture(this.uploadTexture);
    this.releaseTarget(this.pingTarget);
    this.releaseTarget(this.pongTarget);
    this.releaseTarget(this.coverTargets[0]);
    this.releaseTarget(this.coverTargets[1]);
  }
}

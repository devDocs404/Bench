// three.js model viewer. Renders on demand only (no idle render loop), Z up like slicers.
import * as THREE from "three";
import { OrbitControls } from "three/addons/controls/OrbitControls.js";

export type ViewName = "front" | "back" | "left" | "right" | "top" | "bottom" | "iso";

/** Where Viewer.svelte gets a model that isn't a project file (the standalone viewer window). */
export type ViewerSource = {
  /** Cache key, unique per model. */
  key: string;
  mesh: () => Promise<Float32Array>;
  thickness: () => Promise<Float32Array>;
};

const VIEW_DIRS: Record<ViewName, [number, number, number]> = {
  front: [0, -1, 0],
  back: [0, 1, 0],
  left: [-1, 0, 0],
  right: [1, 0, 0],
  top: [0, 0, 1],
  bottom: [0, 0, -1],
  iso: [1, -1, 0.8],
};

export class ModelViewer {
  private renderer: THREE.WebGLRenderer;
  private scene = new THREE.Scene();
  private persp: THREE.PerspectiveCamera;
  private ortho: THREE.OrthographicCamera;
  private camera: THREE.PerspectiveCamera | THREE.OrthographicCamera;
  private controls: OrbitControls;
  private grid: THREE.GridHelper;
  private axes = new THREE.AxesHelper(20);
  private models = new Map<number, THREE.Mesh>();
  private boxHelper: THREE.Box3Helper | null = null;
  private material: THREE.MeshStandardMaterial;
  private resizeObs: ResizeObserver;
  private frame = 0;
  private disposed = false;

  constructor(private host: HTMLElement) {
    // "default" lets laptops stay on the integrated GPU instead of waking the dedicated one.
    this.renderer = new THREE.WebGLRenderer({ antialias: true, powerPreference: "default" });
    this.renderer.setPixelRatio(Math.min(window.devicePixelRatio, 2));
    host.appendChild(this.renderer.domElement);

    this.scene.background = new THREE.Color(0x0d0d0d);
    this.scene.add(new THREE.HemisphereLight(0xffffff, 0x444455, 1.6));
    const sun = new THREE.DirectionalLight(0xffffff, 1.8);
    sun.position.set(1, -2, 3);
    this.scene.add(sun);

    this.persp = new THREE.PerspectiveCamera(40, 1, 0.1, 100000);
    this.ortho = new THREE.OrthographicCamera(-1, 1, 1, -1, -100000, 100000);
    for (const c of [this.persp, this.ortho]) c.up.set(0, 0, 1);
    this.camera = this.persp;

    this.grid = new THREE.GridHelper(220, 22, 0x3a3a3a, 0x1f1f1f);
    this.grid.rotation.x = Math.PI / 2; // into the XY plane
    this.scene.add(this.grid, this.axes);

    this.material = new THREE.MeshStandardMaterial({
      color: 0x5aa9e6,
      metalness: 0.05,
      roughness: 0.6,
      side: THREE.DoubleSide,
      // Facet normals come from the shader, so meshes need no normal buffer (saves a
      // copy the size of the mesh in RAM and on the GPU) and still look faceted like a slicer.
      flatShading: true,
    });

    this.controls = new OrbitControls(this.camera, this.renderer.domElement);
    this.controls.addEventListener("change", () => this.requestRender());

    this.resizeObs = new ResizeObserver(() => this.resize());
    this.resizeObs.observe(host);
    this.resize();
    this.setView("iso");
  }

  requestRender() {
    if (this.frame || this.disposed) return;
    this.frame = requestAnimationFrame(() => {
      this.frame = 0;
      this.renderer.render(this.scene, this.camera);
    });
  }

  private resize() {
    const w = Math.max(1, this.host.clientWidth);
    const h = Math.max(1, this.host.clientHeight);
    this.renderer.setSize(w, h, false);
    this.persp.aspect = w / h;
    this.persp.updateProjectionMatrix();
    this.updateOrthoFrustum();
    this.requestRender();
  }

  private updateOrthoFrustum() {
    const w = Math.max(1, this.host.clientWidth);
    const h = Math.max(1, this.host.clientHeight);
    const dist = this.persp.position.distanceTo(this.controls?.target ?? new THREE.Vector3());
    const halfH = Math.max(1, dist * Math.tan(THREE.MathUtils.degToRad(this.persp.fov / 2)));
    const halfW = halfH * (w / h);
    Object.assign(this.ortho, { left: -halfW, right: halfW, top: halfH, bottom: -halfH });
    this.ortho.updateProjectionMatrix();
  }

  /** Adds or replaces a model. Positions: 9 floats per triangle. Placed centred on the bed, resting on Z=0. */
  setModel(id: number, positions: Float32Array, color?: string) {
    this.removeModel(id);
    const geom = new THREE.BufferGeometry();
    geom.setAttribute("position", new THREE.BufferAttribute(positions, 3));
    geom.computeBoundingBox();
    const bb = geom.boundingBox!;
    const mat = this.material.clone();
    if (color) mat.color.set(color);
    const mesh = new THREE.Mesh(geom, mat);
    mesh.userData.color = mat.color.getHex();
    mesh.position.set(-(bb.min.x + bb.max.x) / 2, -(bb.min.y + bb.max.y) / 2, -bb.min.z);
    this.models.set(id, mesh);
    this.scene.add(mesh);
    this.updateBoxHelper();
    this.fit();
  }

  removeModel(id: number) {
    const m = this.models.get(id);
    if (!m) return;
    this.scene.remove(m);
    m.geometry.dispose();
    (m.material as THREE.Material).dispose();
    this.models.delete(id);
    this.updateBoxHelper();
    this.requestRender();
  }

  clear() {
    for (const id of [...this.models.keys()]) this.removeModel(id);
  }

  setVisible(id: number, visible: boolean) {
    const m = this.models.get(id);
    if (m) m.visible = visible;
    this.requestRender();
  }

  /**
   * Thin-wall colouring. `map` holds one thickness (mm, -1 = unknown) per triangle;
   * red under `minMm`, amber under `preferredMm`, neutral grey elsewhere. `null` restores the material colour.
   */
  setThickness(id: number, map: Float32Array | null, minMm = 1.2, preferredMm = 1.6, scale = 1) {
    const m = this.models.get(id);
    if (!m) return;
    const mat = m.material as THREE.MeshStandardMaterial;
    const geom = m.geometry;
    if (!map) {
      if (geom.getAttribute("color")) {
        // Frees the colour buffer on the GPU too; positions re-upload on the next frame.
        geom.dispose();
        geom.deleteAttribute("color");
      }
      mat.vertexColors = false;
      mat.color.setHex(m.userData.color ?? 0x5aa9e6);
    } else {
      const tris = geom.getAttribute("position").count / 3;
      // One byte per channel (normalised): a quarter of the memory of float colours.
      const colors = new Uint8Array(tris * 9);
      const red = [240, 69, 69], amber = [245, 158, 26], ok = [158, 163, 168], unknown = [107, 107, 112];
      const s = scale > 0 ? scale : 1;
      for (let i = 0; i < tris; i++) {
        const t = i < map.length ? map[i] : -1;
        const c = !(t >= 0) ? unknown : t * s < minMm ? red : t * s < preferredMm ? amber : ok;
        for (let v = 0; v < 3; v++) colors.set(c, i * 9 + v * 3);
      }
      if (geom.getAttribute("color")) geom.dispose(); // drop the old colour buffer
      geom.setAttribute("color", new THREE.BufferAttribute(colors, 3, true));
      mat.vertexColors = true;
      mat.color.setHex(0xffffff);
    }
    mat.needsUpdate = true;
    this.requestRender();
  }

  setWireframe(on: boolean) {
    for (const m of this.models.values()) (m.material as THREE.MeshStandardMaterial).wireframe = on;
    this.requestRender();
  }

  setGrid(on: boolean) {
    this.grid.visible = on;
    this.axes.visible = on;
    this.requestRender();
  }

  setBoundingBox(on: boolean) {
    if (this.boxHelper) this.boxHelper.visible = on;
    this.requestRender();
  }

  setOrthographic(on: boolean) {
    const next = on ? this.ortho : this.persp;
    if (next === this.camera) return;
    next.position.copy(this.camera.position);
    next.quaternion.copy(this.camera.quaternion);
    this.camera = next;
    this.controls.object = next;
    this.updateOrthoFrustum();
    this.controls.update();
    this.requestRender();
  }

  private sceneBox(): THREE.Box3 {
    const box = new THREE.Box3();
    for (const m of this.models.values()) if (m.visible) box.expandByObject(m);
    if (box.isEmpty()) box.set(new THREE.Vector3(-50, -50, 0), new THREE.Vector3(50, 50, 50));
    return box;
  }

  private updateBoxHelper() {
    const visible = this.boxHelper?.visible ?? false;
    if (this.boxHelper) {
      this.scene.remove(this.boxHelper);
      this.boxHelper.dispose();
      this.boxHelper = null;
    }
    if (this.models.size === 0) return;
    this.boxHelper = new THREE.Box3Helper(this.sceneBox(), 0x3291ff);
    this.boxHelper.visible = visible;
    this.scene.add(this.boxHelper);
  }

  /** Fit all visible models, keeping the current view direction. */
  fit() {
    const box = this.sceneBox();
    const center = box.getCenter(new THREE.Vector3());
    const radius = Math.max(1, box.getSize(new THREE.Vector3()).length() / 2);
    const dir = this.camera.position.clone().sub(this.controls.target).normalize();
    if (dir.lengthSq() === 0) dir.set(1, -1, 0.8).normalize();
    const dist = radius / Math.sin(THREE.MathUtils.degToRad(this.persp.fov / 2));
    this.controls.target.copy(center);
    this.camera.position.copy(center).addScaledVector(dir, dist);
    this.persp.position.copy(this.camera.position);
    this.updateOrthoFrustum();
    this.ortho.zoom = 1;
    this.ortho.updateProjectionMatrix();
    this.controls.update();
    this.requestRender();
  }

  setView(view: ViewName) {
    const [x, y, z] = VIEW_DIRS[view];
    const dir = new THREE.Vector3(x, y, z).normalize();
    // Looking straight down/up Z: use Y as the screen-up direction to avoid a degenerate basis.
    const up = Math.abs(dir.z) > 0.99 ? new THREE.Vector3(0, 1, 0) : new THREE.Vector3(0, 0, 1);
    for (const c of [this.persp, this.ortho]) c.up.copy(up);
    this.camera.position.copy(this.controls.target).add(dir);
    this.fit();
  }

  dispose() {
    if (this.disposed) return;
    this.disposed = true;
    cancelAnimationFrame(this.frame);
    this.frame = 0;
    this.resizeObs.disconnect();
    this.clear();
    this.boxHelper?.dispose();
    this.grid.dispose();
    this.axes.dispose();
    this.material.dispose();
    this.controls.dispose();
    this.renderer.renderLists.dispose();
    this.renderer.dispose();
    // Give the GPU context back now instead of whenever the browser gets round to it.
    this.renderer.forceContextLoss();
    this.renderer.domElement.remove();
  }
}

# Screenshot Capture Rewrite Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Delete and reimplement the Windows region-screenshot pipeline so freeze frames are real screen content (no black/flat frames), with the same V1 UX: select → annotate (rect/arrow/text/mosaic) → copy/save.

**Architecture:** Hide all app windows first, GDI-capture the cursor monitor into an in-memory RGBA session plus a display temp image, then show the fullscreen `screenshot` webview over that freeze. Frontend selection is normalized 0..1; crop always multiplies against the memory frame. No live `capture_region` fallback.

**Tech Stack:** Tauri 2, Rust 2021, `windows-sys` GDI/DWM, `image` crate, React 18 + TypeScript, `@tauri-apps/api`.

**Spec:** `docs/superpowers/specs/2026-07-15-screenshot-rewrite-design.md`

## Global Constraints

- Platform: Windows only for capture; non-Windows stubs return clear errors.
- Product flow: freeze → drag select → optional annotate (rect/arrow/text/mosaic) → copy and/or save PNG → Esc cancels.
- Coordinates: frontend ↔ backend exchange **only** normalized `nx,ny,nw,nh` in `[0,1]`; crop uses session memory pixels.
- Hard capture order: hide windows → clear display affinity → `DwmFlush` + short sleep → GDI freeze → quality check → session store → position/show overlay → emit `screenshot-reset`.
- No DXGI this round; no window snap; no live capture fallback; no empty `freezePath` success path.
- Keep invoke names where possible: `start_screenshot`, `switch_screenshot_monitor`, `cancel_screenshot`, `finish_screenshot`, `crop_screenshot_region`, `save_screenshot`, `copy_image_file_to_clipboard`, `write_temp_png`. **Remove** `capture_region`.
- Default save dir: config `screenshot_dir` or `Pictures/浮光截图`.
- Chinese user-facing errors; log prefix `[FuGuang/浮光]`.
- TDD for Rust pure logic (`geometry`, quality heuristics, save); manual QA for GDI/UI.

---

## File map

| Path | Role |
|------|------|
| Create `src-tauri/src/shot/geometry.rs` | Pure norm↔pixel crop math |
| Rewrite `src-tauri/src/shot/capture.rs` | GDI capture + quality + temp files |
| Rewrite `src-tauri/src/shot/session.rs` | In-memory freeze session |
| Keep/light-touch `src-tauri/src/shot/save.rs` | Save dir + clipboard copy |
| Rewrite `src-tauri/src/shot/mod.rs` | Module exports |
| Rewrite `src-tauri/src/commands/shot_cmd.rs` | Commands + hard start order |
| Modify `src-tauri/src/lib.rs` | Register commands; drop `capture_region` |
| Rewrite `src/components/ScreenshotOverlay.tsx` | Select/adjust UI; no live fallback |
| Rewrite `src/components/AnnotateCanvas.tsx` | Four tools + export copy/save |
| Touch if needed `src/App.tsx`, `launch_cmd.rs` | Still call `start_screenshot` |

---

### Task 1: Geometry (norm → pixel)

**Files:**
- Create: `src-tauri/src/shot/geometry.rs`
- Modify: `src-tauri/src/shot/mod.rs` (export module)
- Test: unit tests inside `geometry.rs`

**Interfaces:**
- Produces:
  - `pub struct PixelRect { pub x: u32, pub y: u32, pub width: u32, pub height: u32 }`
  - `pub fn norm_to_pixel(nx, ny, nw, nh, img_w, img_h) -> Result<PixelRect, String>`

- [ ] **Step 1: Add module + failing tests**

Create `src-tauri/src/shot/geometry.rs`:

```rust
//! Normalized rect (0..1) → integer pixel crop inside an image.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PixelRect {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
}

/// Map normalized selection to inclusive-start exclusive-end style pixel rect.
/// Rejects non-finite, non-positive size, empty image, or fully out-of-range after clamp
/// that would yield zero area.
pub fn norm_to_pixel(
    nx: f64,
    ny: f64,
    nw: f64,
    nh: f64,
    img_w: u32,
    img_h: u32,
) -> Result<PixelRect, String> {
    todo!("implement in step 3")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn full_frame() {
        let r = norm_to_pixel(0.0, 0.0, 1.0, 1.0, 1920, 1080).unwrap();
        assert_eq!(r, PixelRect { x: 0, y: 0, width: 1920, height: 1080 });
    }

    #[test]
    fn quarter_top_left() {
        let r = norm_to_pixel(0.0, 0.0, 0.5, 0.5, 100, 100).unwrap();
        assert_eq!(r, PixelRect { x: 0, y: 0, width: 50, height: 50 });
    }

    #[test]
    fn clamps_to_image() {
        let r = norm_to_pixel(0.9, 0.9, 0.5, 0.5, 100, 100).unwrap();
        assert_eq!(r.x + r.width, 100);
        assert_eq!(r.y + r.height, 100);
        assert!(r.width >= 1 && r.height >= 1);
    }

    #[test]
    fn rejects_zero_image() {
        assert!(norm_to_pixel(0.0, 0.0, 1.0, 1.0, 0, 100).is_err());
    }

    #[test]
    fn rejects_non_positive_norm_size() {
        assert!(norm_to_pixel(0.1, 0.1, 0.0, 0.2, 100, 100).is_err());
        assert!(norm_to_pixel(0.1, 0.1, 0.2, -0.1, 100, 100).is_err());
    }

    #[test]
    fn rejects_nan() {
        assert!(norm_to_pixel(f64::NAN, 0.0, 0.2, 0.2, 100, 100).is_err());
    }
}
```

Update `src-tauri/src/shot/mod.rs` to include `pub mod geometry;` (keep existing modules for now so the crate still builds until later tasks replace them).

- [ ] **Step 2: Run tests — expect FAIL**

```powershell
cd src-tauri; cargo test geometry:: -- --nocapture
```

Expected: compile error or panic on `todo!`.

- [ ] **Step 3: Implement `norm_to_pixel`**

```rust
pub fn norm_to_pixel(
    nx: f64,
    ny: f64,
    nw: f64,
    nh: f64,
    img_w: u32,
    img_h: u32,
) -> Result<PixelRect, String> {
    if img_w == 0 || img_h == 0 {
        return Err("图像尺寸无效".into());
    }
    if ![nx, ny, nw, nh].iter().all(|v| v.is_finite()) {
        return Err("选区参数无效".into());
    }
    if nw <= 0.0 || nh <= 0.0 {
        return Err("选区太小".into());
    }

    let iw = img_w as f64;
    let ih = img_h as f64;
    let x0 = (nx.clamp(0.0, 1.0) * iw).floor() as i64;
    let y0 = (ny.clamp(0.0, 1.0) * ih).floor() as i64;
    let x1 = ((nx + nw).clamp(0.0, 1.0) * iw).ceil() as i64;
    let y1 = ((ny + nh).clamp(0.0, 1.0) * ih).ceil() as i64;

    let x0 = x0.clamp(0, img_w as i64);
    let y0 = y0.clamp(0, img_h as i64);
    let x1 = x1.clamp(x0 + 1, img_w as i64);
    let y1 = y1.clamp(y0 + 1, img_h as i64);

    Ok(PixelRect {
        x: x0 as u32,
        y: y0 as u32,
        width: (x1 - x0) as u32,
        height: (y1 - y0) as u32,
    })
}
```

- [ ] **Step 4: Run tests — expect PASS**

```powershell
cd src-tauri; cargo test geometry:: -- --nocapture
```

- [ ] **Step 5: Commit**

```powershell
git add src-tauri/src/shot/geometry.rs src-tauri/src/shot/mod.rs
git commit -m "feat(shot): add norm-to-pixel geometry helpers"
```

---

### Task 2: Capture module rewrite (GDI + quality)

**Files:**
- Rewrite: `src-tauri/src/shot/capture.rs`
- Modify: `src-tauri/src/shot/mod.rs` exports
- Test: unit tests for quality helper + dimension validation (GDI itself is manual)

**Interfaces:**
- Consumes: `image::RgbaImage`
- Produces:
  - `CaptureBounds { left: i32, top: i32, width: u32, height: u32 }`
  - `CapturedFrame { path: String, image: RgbaImage, pixel_width: u32, pixel_height: u32 }`
  - `capture_monitor_bounds_frame(bounds: CaptureBounds) -> Result<CapturedFrame, String>`
  - `crop_rgba_image(img, x, y, w, h) -> Result<RgbaImage, String>`
  - `write_rgba_to_temp_png(img) -> Result<String, String>`
  - `write_temp_png(bytes: &[u8]) -> Result<String, String>`
  - `cleanup_old_temp_shots(keep_newest: usize)`
  - `looks_like_failed_capture(avg, min_v, max_v) -> bool` (pub(crate) or tested via capture path)
  - **Do not export** `capture_region_in_bounds_to_temp_png` (live fallback removed)

- [ ] **Step 1: Replace `capture.rs` with clean API + quality tests**

Keep Win32 GDI path but simplify:

1. `GetDC(NULL)` only (never desktop HWND).
2. `BitBlt` with `SRCCOPY | CAPTUREBLT`, then quality sample; on failure retry `SRCCOPY` only (or reverse order if first fails).
3. Convert BGRA → RGBA, alpha 255.
4. Display file: fast PNG or JPEG under `%TEMP%/FuGuang-screenshots/` is fine; crop source is always full-res memory.
5. On quality failure after retry → `Err("截取画面异常（可能为黑屏），请重试".into())` — do not return a black frame as `Ok`.

Quality helper tests:

```rust
#[test]
fn pure_black_is_failed() {
    assert!(looks_like_failed_capture(0, 0, 0));
}

#[test]
fn normal_range_is_ok() {
    assert!(!looks_like_failed_capture(120, 10, 240));
}
```

`crop_rgba_image`: use image crate view/crop; validate bounds.

`write_temp_png`: write bytes to managed temp path (used by AnnotateCanvas export).

Remove all live-region helpers used only by old `capture_region`.

- [ ] **Step 2: Compile + unit tests**

```powershell
cd src-tauri; cargo test shot::capture:: -- --nocapture
```

Expected: quality + crop unit tests pass. (Full-screen GDI not unit-tested.)

- [ ] **Step 3: Commit**

```powershell
git add src-tauri/src/shot/capture.rs src-tauri/src/shot/mod.rs
git commit -m "feat(shot): rewrite GDI capture with quality gate"
```

---

### Task 3: Session rewrite

**Files:**
- Rewrite: `src-tauri/src/shot/session.rs`
- Modify: `src-tauri/src/shot/mod.rs`

**Interfaces:**
- Consumes: `CaptureBounds`, `CapturedFrame`, `geometry::norm_to_pixel`, `capture::crop_rgba_image`, `write_rgba_to_temp_png`
- Produces:
  - `pub struct ShotFrameCache` (or rename `ShotSession`; keep type name `ShotFrameCache` if `lib.rs` already manages it)
  - `new()`, `begin(bounds)`, `replace(frame)`, `clear()`
  - `bounds() -> Option<CaptureBounds>`
  - `freeze_path() -> Option<String>`
  - `pixel_size() -> Option<(u32,u32)>`
  - `crop_normalized(nx,ny,nw,nh) -> Result<String, String>`  
    - **No** physical-pixel auto-detect dual path  
    - **No** required `path` arg for crop truth  
    - Uses `geometry::norm_to_pixel` + memory image only

- [ ] **Step 1: Rewrite session + unit test with synthetic image**

```rust
#[test]
fn crop_normalized_writes_png() {
    let cache = ShotFrameCache::new();
    let bounds = CaptureBounds { left: 0, top: 0, width: 10, height: 10 };
    cache.begin(bounds);
    let mut img = image::RgbaImage::new(10, 10);
    for p in img.pixels_mut() {
        *p = image::Rgba([10, 20, 30, 255]);
    }
    // write a real temp display path via capture::write_rgba_to_temp_png
    let path = super::capture::write_rgba_to_temp_png(&img).unwrap();
    cache.replace(CapturedFrame {
        path,
        image: img,
        pixel_width: 10,
        pixel_height: 10,
    });
    let out = cache.crop_normalized(0.0, 0.0, 0.5, 0.5).unwrap();
    assert!(std::path::Path::new(&out).is_file());
}
```

- [ ] **Step 2: Run tests**

```powershell
cd src-tauri; cargo test shot::session:: -- --nocapture
```

- [ ] **Step 3: Commit**

```powershell
git add src-tauri/src/shot/session.rs src-tauri/src/shot/mod.rs
git commit -m "feat(shot): rewrite freeze session with memory-only crop"
```

---

### Task 4: `save.rs` keep + export surface

**Files:**
- Modify only if needed: `src-tauri/src/shot/save.rs`, `src-tauri/src/shot/mod.rs`

**Interfaces:**
- Keep:
  - `default_screenshot_dir(config: &AppConfig) -> PathBuf`
  - `save_screenshot(temp_path, dest_dir, config) -> Result<String, String>`
  - `copy_image_file_to_clipboard(path) -> Result<(), String>`

- [ ] **Step 1: Run existing save tests**

```powershell
cd src-tauri; cargo test shot::save:: -- --nocapture
```

Expected: PASS. If anything broke due to module changes, fix exports only — do not redesign filenames.

- [ ] **Step 2: Commit only if files changed**

```powershell
git add src-tauri/src/shot/save.rs src-tauri/src/shot/mod.rs
git commit -m "chore(shot): keep save/clipboard helpers for rewrite"
```

(Skip commit if no diff.)

---

### Task 5: Command layer rewrite (`shot_cmd.rs`)

**Files:**
- Rewrite: `src-tauri/src/commands/shot_cmd.rs`
- Modify: `src-tauri/src/lib.rs` (command list)
- Touch: `src-tauri/src/commands/launch_cmd.rs` only if `start_screenshot_inner` signature changes (keep `pub fn start_screenshot_inner(app: &AppHandle) -> Result<(), String>`)

**Interfaces:**
- Produces Tauri commands (exact invoke names):

```rust
start_screenshot(app) -> Result<(), String>
switch_screenshot_monitor(app, frame_cache, monitor_index: u32) -> Result<(), String>
cancel_screenshot(app) -> Result<(), String>
finish_screenshot(app) -> Result<(), String>  // same as cancel
list_shot_monitors(app) -> Result<Vec<MonitorInfoDto>, String>  // optional keep for FE
crop_screenshot_region(frame_cache, nx: f64, ny: f64, nw: f64, nh: f64) -> Result<String, String>
// Prefer flat args. If FE currently uses payload JSON, accept either:
//  - flat nx/ny/nw/nh, OR
//  - single serde_json::Value with those keys (no freezePath required)
save_screenshot(state, temp_path, dest_dir) -> Result<String, String>
copy_image_file_to_clipboard(path) -> Result<(), String>
write_temp_png(bytes: Vec<u8>) -> Result<String, String>
```

- **Delete** command `capture_region` and remove from `lib.rs` `generate_handler!`.

**`start_screenshot_inner` algorithm (must match spec):**

```text
1. monitor_index = cursor monitor
2. bounds = physical bounds of that monitor
3. frame_cache.begin(bounds)
4. hide screenshot + main windows
5. set_exclude_from_capture(false) on both
6. DwmFlush + sleep ~16–32ms
7. capture_monitor_bounds_frame(bounds)  // Err => clear + return Err (do not show overlay)
8. frame_cache.replace(frame)
9. prepare_screenshot_monitor (position/size to physical bounds)
10. set_always_on_top(true); show; focus
11. emit screenshot-reset { monitorIndex, freezePath, pixelWidth, pixelHeight, monitorCount }
   // NO snapWindows field required
12. return Ok(())
```

`switch_screenshot_monitor`: hide shot → clear affinity → flush/sleep → capture → replace → reposition → show → emit reset.

`cancel_screenshot_inner`: `frame_cache.clear()`, hide shot, clear affinity.

Crop command: only `frame_cache.crop_normalized(...)`. On missing session → `Err("冻结画面已失效，请重新截图")`.

- [ ] **Step 1: Rewrite `shot_cmd.rs` and update `lib.rs` handler list**

Remove `capture_region` from:

```rust
// lib.rs generate_handler — remove this line:
commands::shot_cmd::capture_region,
```

Ensure `ShotFrameCache` is still `app.manage(ShotFrameCache::new())` in setup (search existing `manage` calls; keep one).

- [ ] **Step 2: Compile**

```powershell
cd src-tauri; cargo check
```

Expected: success. Fix any `launch_cmd` import breakages.

- [ ] **Step 3: Run all shot unit tests**

```powershell
cd src-tauri; cargo test shot:: -- --nocapture
```

- [ ] **Step 4: Commit**

```powershell
git add src-tauri/src/commands/shot_cmd.rs src-tauri/src/lib.rs src-tauri/src/commands/launch_cmd.rs
git commit -m "feat(shot): rewrite screenshot commands without live fallback"
```

---

### Task 6: Frontend `ScreenshotOverlay` rewrite

**Files:**
- Rewrite: `src/components/ScreenshotOverlay.tsx`
- CSS: reuse classes in `src/App.css` where possible; only add minimal styles if missing (search `.shot-` / `.screenshot` prefixes)

**Interfaces:**
- Consumes:
  - event `screenshot-reset` with `{ monitorIndex, freezePath, pixelWidth, pixelHeight, monitorCount }`
  - `invoke("cancel_screenshot")`
  - `invoke("finish_screenshot")`
  - `invoke("switch_screenshot_monitor", { monitorIndex })`
  - `invoke("crop_screenshot_region", …)` → `string` path  
    Match whatever Task 5 chose (prefer flat `{ nx, ny, nw, nh }` or `{ payload: { nx, ny, nw, nh } }` — implementer must align FE+BE in this task if needed)
  - `invoke("copy_image_file_to_clipboard", { path })`
  - `invoke("save_screenshot", { tempPath, destDir: null })`
  - `<AnnotateCanvas imagePath onBack onClose onStatus />`
- Produces: phases `select | adjust | annotate`; no call to `capture_region`

**Required behavior:**

1. On reset: store freeze path/URL via `convertFileSrc`, clear selection, phase=`select`, set pixel size + monitor index/count.
2. If `freezePath` empty or image `onError` → show status + `cancel_screenshot`.
3. Drag select with normalized rect + percentage CSS; Shift = square.
4. Adjust phase: move + 8 handles.
5. Toolbar: 复制 / 保存 / 标注 / 重选 / 取消; multi-monitor prev/next if `monitorCount > 1`.
6. 复制/保存 without annotate: crop then copy/save then delayed `finish_screenshot`.
7. 标注: crop once → `setTempPath` → phase annotate.
8. Esc → cancel.
9. **Remove** snap window hover logic entirely.
10. **Remove** branch `if (freezePath) crop else capture_region`.

Simplified structure outline:

```tsx
export function ScreenshotOverlay() {
  // state: phase, rect, freezePath, freezeUrl, pixelW/H, monitorIndex/count, busy, status, tempPath
  // listen screenshot-reset
  // pointer handlers on overlay for select/adjust
  // if phase === "annotate" && tempPath → <AnnotateCanvas ... onClose={() => invoke("finish_screenshot")} onBack={reselect} />
}
```

Keep UX labels in Chinese.

- [ ] **Step 1: Rewrite component (delete dual-path crop)**

- [ ] **Step 2: Typecheck**

```powershell
npx tsc --noEmit
```

Expected: no errors related to screenshot components.

- [ ] **Step 3: Commit**

```powershell
git add src/components/ScreenshotOverlay.tsx src/App.css
git commit -m "feat(shot): rewrite screenshot overlay selection UI"
```

---

### Task 7: Frontend `AnnotateCanvas` rewrite (four tools)

**Files:**
- Rewrite: `src/components/AnnotateCanvas.tsx`

**Interfaces:**
- Props unchanged:
  ```ts
  export type AnnotateTool = "rect" | "arrow" | "text" | "mosaic";
  export interface AnnotateCanvasProps {
    imagePath: string;
    onBack: () => void;
    onClose: () => void;
    onStatus?: (msg: string | null) => void;
  }
  ```
- Consumes: `write_temp_png`, `copy_image_file_to_clipboard`, `save_screenshot`
- Tools only: rect, arrow, text, mosaic
- Undo at least one step (Ctrl+Z); redo optional
- Export: base image + annotations → PNG bytes → `write_temp_png` → copy/save → `onClose()` after short delay

Clean up vs old file:

- Drop dead complexity not needed for V1 four tools
- Keep canvas pixel mapping via `getBoundingClientRect` scale
- Load `imagePath` via `convertFileSrc`
- on load error → `onStatus("加载截图失败")`

- [ ] **Step 1: Rewrite AnnotateCanvas**

- [ ] **Step 2: Typecheck**

```powershell
npx tsc --noEmit
```

- [ ] **Step 3: Commit**

```powershell
git add src/components/AnnotateCanvas.tsx
git commit -m "feat(shot): rewrite annotate canvas for four tools"
```

---

### Task 8: Wiring audit + dead code purge

**Files:**
- Grep and fix: `src/`, `src-tauri/src/`
- Possibly: `src/App.tsx` (already `invoke("start_screenshot")` — should stay)

- [ ] **Step 1: Grep for removed API**

```powershell
rg "capture_region|snapWindows|snap_windows|live fallback" src src-tauri/src
```

Expected: no remaining production references (comments in docs/spec OK).

- [ ] **Step 2: Full Rust test + frontend typecheck**

```powershell
cd src-tauri; cargo test -- --nocapture
npx tsc --noEmit
```

- [ ] **Step 3: Commit if cleanup remains**

```powershell
git add -A src src-tauri/src
git commit -m "chore(shot): purge live-capture remnants after rewrite"
```

---

### Task 9: Manual QA (black-frame regression)

**Files:** none (checklist)

- [ ] **Step 1: Run app**

```powershell
npm run tauri dev
```

- [ ] **Step 2: Checklist (mark results in commit message or local notes)**

| Case | Pass? |
|------|-------|
| Panel button starts screenshot | |
| Bound hotkey starts screenshot | |
| Freeze background shows real desktop (not black/flat) | |
| Hide panel first, then hotkey — still non-black | |
| Drag select, adjust handles | |
| Shift square select | |
| Copy without annotate | |
| Save without annotate (file under 浮光截图 or config dir) | |
| Annotate: rect, arrow, text, mosaic + undo | |
| Annotate copy + save | |
| Esc cancels from select/adjust/annotate | |
| Dual monitor switch re-freezes correct screen (if available) | |
| DPI 125% or 150%: selection crop aligns | |
| Failed capture shows error and does not leave stuck overlay | |

- [ ] **Step 3: Final commit if any QA fixes**

```powershell
git commit -m "fix(shot): address manual QA findings for freeze pipeline"
```

---

## Self-review (plan vs spec)

| Spec requirement | Task |
|------------------|------|
| Delete/rewrite shot + shot_cmd + overlay + annotate | 2–7 |
| Hide-then-GDI hard order | 5 |
| Memory session crop + norm 0..1 | 1, 3, 5, 6 |
| Quality gate / no black success | 2, 5 |
| No live fallback / no empty freeze success | 5, 6, 8 |
| Four tools + copy/save | 6, 7 |
| Multi-monitor switch re-freeze | 5, 6 |
| save dir config / default | 4 |
| No DXGI / snap / long shot | Global + Task 6 removes snap |
| Unit tests geometry/quality/save | 1, 2, 4 |
| Manual black-frame QA | 9 |

**Placeholder scan:** none intentional.  
**Type consistency:** `ShotFrameCache`, `CaptureBounds`, `CapturedFrame`, `crop_normalized(nx…)`, command names listed in Task 5.

---

## Execution handoff

Plan complete and saved to `docs/superpowers/plans/2026-07-15-screenshot-rewrite.md`.

**Two execution options:**

1. **Subagent-Driven (recommended)** — fresh subagent per task, review between tasks  
2. **Inline Execution** — run tasks in this session with executing-plans checkpoints  

Which approach?

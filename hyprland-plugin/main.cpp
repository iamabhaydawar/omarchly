// omarchly-capture: a Hyprland plugin that leaves hidden windows out of
// whole-screen captures instead of covering them with black.
//
// Hyprland builds a whole-screen capture (screen share, recording,
// screenshot) by copying the finished frame and painting a black box over
// every window or layer with no_screen_share. Window, workspace and region
// captures by workspace already draw the scene again with those surfaces
// left out. While a no_screen_share surface is on the captured monitor, this
// plugin draws whole-screen captures the same way, so the capture shows the
// desktop and windows behind it. Otherwise Hyprland's own code runs
// unchanged.
//
// Built against the installed Hyprland headers; it refuses to load into a
// different Hyprland build.

#include <bits/stdc++.h>

#define private public
#define protected public
#include <hyprland/src/plugins/PluginAPI.hpp>
#include <hyprland/src/managers/screenshare/ScreenshareManager.hpp>
#include <hyprland/src/managers/SessionLockManager.hpp>
#include <hyprland/src/pointer/PointerManager.hpp>
#include <hyprland/src/render/Renderer.hpp>
#include <hyprland/src/render/SceneResources.hpp>
#include <hyprland/src/render/scene/SceneSelection.hpp>
#include <hyprland/src/output/Monitor.hpp>
#include <hyprland/src/workspace/HLWorkspace.hpp>
#include <hyprland/src/desktop/view/LayerSurface.hpp>
#include <hyprland/src/desktop/view/window/Window.hpp>
#include <hyprland/src/desktop/state/LayerState.hpp>
#include <hyprland/src/desktop/state/WindowState.hpp>
#undef private
#undef protected

using namespace Screenshare;

static HANDLE         g_handle         = nullptr;
static CFunctionHook* g_beginCopyHook  = nullptr;
static CFunctionHook* g_renderMonHook  = nullptr;
static long           g_capturesDrawn  = 0;

using BeginCopyFn     = bool (*)(CScreenshareFrame*, SP<Render::IFramebuffer>);
using RenderMonitorFn = void (*)(CScreenshareFrame*, Render::CRenderContext&);

// Is any no_screen_share layer or window showing on this monitor?
static bool hiddenSurfaceOn(PHLMONITOR mon) {
    const CBox monBox = mon->logicalBox();
    for (auto const& l : Desktop::layerState()->layers()) {
        if (!l || !l->m_ruleApplicator->noScreenShare().valueOrDefault())
            continue;
        if (!l->mapped() || !l->acceptsInput() || !l->alphaNonZero())
            continue;
        const auto pos  = l->position(Desktop::View::IGeometric::GEOMETRIC_CURRENT);
        const auto size = l->size(Desktop::View::IGeometric::GEOMETRIC_CURRENT);
        if (!CBox{pos, size}.intersection(monBox).empty())
            return true;
    }
    for (auto const& w : Desktop::windowState()->windows()) {
        if (!w || !w->m_ruleApplicator->noScreenShare().valueOrDefault() || w->isHidden())
            continue;
        if (g_pHyprRenderer->shouldRenderWindow(w, mon))
            return true;
    }
    return false;
}

// Only plain whole-monitor captures of an unrotated monitor; everything
// else (regions, rotated monitors, a locked session) stays Hyprland's.
static bool takeOver(CScreenshareFrame* frame) {
    const auto& s = frame->m_session;
    if (!s || s->m_type != SHARE_MONITOR || s->m_captureBox.pos() != Vector2D{})
        return false;
    const auto mon = s->monitor();
    if (!mon || mon->m_transform != WL_OUTPUT_TRANSFORM_NORMAL || !mon->m_activeWorkspace)
        return false;
    if (g_pSessionLockManager && g_pSessionLockManager->isSessionLocked())
        return false;
    return hiddenSurfaceOn(mon);
}

// Begins the capture the way Hyprland begins a workspace capture: scene
// resources of its own (so blur works and the monitor's are untouched), the
// monitor's projection, and "capture" set, which makes the renderer skip
// no_screen_share surfaces.
static bool hkBeginCopy(CScreenshareFrame* frame, SP<Render::IFramebuffer> framebuffer) {
    if (!takeOver(frame))
        return ((BeginCopyFn)g_beginCopyHook->m_original)(frame, framebuffer);

    auto& session = frame->m_session;
    if (!session->m_sceneResources)
        session->m_sceneResources = makeShared<Render::CSceneResources>(g_pHyprRenderer->createFB("omarchly capture blur"),
                                                                        Render::SSceneBufferDescription{
                                                                            .format           = DRM_FORMAT_ARGB8888,
                                                                            .imageDescription = NColorManagement::DEFAULT_SRGB_IMAGE_DESCRIPTION,
                                                                        });
    Render::SRenderOptions options;
    options.sceneResources = session->m_sceneResources;

    CRegion damage = frame->m_damage;
    if (!g_pHyprRenderer->beginRender(session->monitor(), damage, framebuffer ? Render::RENDER_MODE_FULL_FAKE : Render::RENDER_MODE_TO_BUFFER,
                                      framebuffer ? nullptr : frame->m_buffer, framebuffer, false, options))
        return ((BeginCopyFn)g_beginCopyHook->m_original)(frame, framebuffer);

    auto& ctx = g_pHyprRenderer->context();
    ctx.m_data.outFB->setImageDescription(NColorManagement::DEFAULT_SRGB_IMAGE_DESCRIPTION);
    ctx.m_data.blockScreenShader = true;
    ctx.m_renderingCapture       = true;
    ctx.m_blockSurfaceFeedback   = true;
    return true;
}

// Draws the monitor's scene without the hidden surfaces, when the capture
// was begun above; otherwise Hyprland's copy-and-black-box.
static void hkRenderMonitor(CScreenshareFrame* frame, Render::CRenderContext& ctx) {
    const auto& session = frame->m_session;
    const bool  ours    = session && session->m_type == SHARE_MONITOR && ctx.m_renderingCapture && session->m_sceneResources &&
        ctx.sceneResources() == session->m_sceneResources && !frame->done();
    if (!ours)
        return ((RenderMonitorFn)g_renderMonHook->m_original)(frame, ctx);

    const auto mon = session->monitor();
    const auto now = Time::steadyNow();
    g_pHyprRenderer->startRenderPass(ctx);
    if (mon->m_activeWorkspace)
        g_pHyprRenderer->renderWorkspace(ctx, mon->m_activeWorkspace, now, Render::eSceneMode::WORKSPACE_WITH_SHELL);
    if (mon->m_activeSpecialWorkspace)
        g_pHyprRenderer->renderWorkspace(ctx, mon->m_activeSpecialWorkspace, now, Render::eSceneMode::WORKSPACE_WINDOWS);

    if (frame->m_overlayCursor) {
        CRegion damage{0, 0, frame->m_bufferSize.x, frame->m_bufferSize.y};
        Pointer::mgr()->renderSoftwareCursorsFor(ctx, mon, now, damage, Pointer::mgr()->untransformedPosition() - mon->m_position, true, true);
    }
    g_capturesDrawn++;
}

static void* findOne(const std::string& name, const std::string& demangledPart) {
    for (auto const& m : HyprlandAPI::findFunctionsByName(g_handle, name)) {
        if (m.demangled.find(demangledPart) != std::string::npos)
            return m.address;
    }
    return nullptr;
}

APICALL EXPORT std::string PLUGIN_API_VERSION() {
    return HYPRLAND_API_VERSION;
}

APICALL EXPORT PLUGIN_DESCRIPTION_INFO PLUGIN_INIT(HANDLE handle) {
    g_handle = handle;

    const std::string hash   = __hyprland_api_get_hash();
    const std::string client = __hyprland_api_get_client_hash();
    if (hash != client) {
        HyprlandAPI::addNotification(handle, "[omarchly-capture] built for a different Hyprland; run the Omarchly installer again", CHyprColor{1.0, 0.3, 0.3, 1.0}, 8000);
        throw std::runtime_error("[omarchly-capture] version mismatch");
    }

    void* beginCopy = findOne("beginCopy", "Screenshare::CScreenshareFrame::beginCopy");
    void* renderMon = findOne("renderMonitor", "Screenshare::CScreenshareFrame::renderMonitor(");
    if (!beginCopy || !renderMon)
        throw std::runtime_error("[omarchly-capture] capture functions not found");

    g_beginCopyHook = HyprlandAPI::createFunctionHook(handle, beginCopy, (void*)&hkBeginCopy);
    g_renderMonHook = HyprlandAPI::createFunctionHook(handle, renderMon, (void*)&hkRenderMonitor);
    if (!g_beginCopyHook || !g_renderMonHook || !g_beginCopyHook->hook() || !g_renderMonHook->hook()) {
        // Never leave one hooked without the other.
        if (g_beginCopyHook)
            g_beginCopyHook->unhook();
        if (g_renderMonHook)
            g_renderMonHook->unhook();
        throw std::runtime_error("[omarchly-capture] couldn't hook the capture functions");
    }

    return {"omarchly-capture", "Leaves no_screen_share windows out of whole-screen captures instead of drawing black boxes", "Omarchly", "1.0"};
}

APICALL EXPORT void PLUGIN_EXIT() {
    // Hyprland removes the hooks after this returns.
}

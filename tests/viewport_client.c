#define _GNU_SOURCE
#include <errno.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/mman.h>
#include <unistd.h>
#include <wayland-client.h>
#include "xdg-shell-client.h"
#include "viewporter-client.h"

static struct wl_compositor *compositor;
static struct wl_shm *shm;
static struct xdg_wm_base *shell;
static struct wp_viewporter *manager;
static int configured;

static void ping(void *data, struct xdg_wm_base *base, uint32_t serial) {
    (void)data; xdg_wm_base_pong(base, serial);
}
static const struct xdg_wm_base_listener shell_listener = {.ping = ping};
static void configure(void *data, struct xdg_surface *surface, uint32_t serial) {
    (void)data; xdg_surface_ack_configure(surface, serial); configured = 1;
}
static const struct xdg_surface_listener surface_listener = {.configure = configure};
static void top_configure(void *d, struct xdg_toplevel *t, int32_t w, int32_t h, struct wl_array *a) {
    (void)d; (void)t; (void)w; (void)h; (void)a;
}
static void close_top(void *d, struct xdg_toplevel *t) { (void)d; (void)t; exit(0); }
static const struct xdg_toplevel_listener top_listener = {.configure = top_configure, .close = close_top};
static void global(void *d, struct wl_registry *r, uint32_t name, const char *interface, uint32_t v) {
    (void)d; (void)v;
    if (!strcmp(interface, "wl_compositor")) compositor = wl_registry_bind(r, name, &wl_compositor_interface, 4);
    else if (!strcmp(interface, "wl_shm")) shm = wl_registry_bind(r, name, &wl_shm_interface, 1);
    else if (!strcmp(interface, "xdg_wm_base")) shell = wl_registry_bind(r, name, &xdg_wm_base_interface, 1);
    else if (!strcmp(interface, "wp_viewporter")) manager = wl_registry_bind(r, name, &wp_viewporter_interface, 1);
}
static void removed(void *d, struct wl_registry *r, uint32_t n) { (void)d; (void)r; (void)n; }
static const struct wl_registry_listener registry_listener = {.global = global, .global_remove = removed};

int main(int argc, char **argv) {
    if (argc != 2) return 2;
    const char *mode = argv[1];
    struct wl_display *display = wl_display_connect(NULL);
    if (!display) return 2;
    struct wl_registry *registry = wl_display_get_registry(display);
    wl_registry_add_listener(registry, &registry_listener, NULL);
    if (wl_display_roundtrip(display) < 0 || !compositor || !shm || !shell || !manager) {
        fprintf(stderr, "required globals missing (viewporter=%d)\n", manager != NULL);
        return 2;
    }
    xdg_wm_base_add_listener(shell, &shell_listener, NULL);
    struct wl_surface *surface = wl_compositor_create_surface(compositor);
    struct wp_viewport *viewport = wp_viewporter_get_viewport(manager, surface);
    uint32_t expected = WP_VIEWPORT_ERROR_BAD_VALUE;
    const char *expected_interface = "wp_viewport";
    if (!strcmp(mode, "duplicate")) {
        (void)wp_viewporter_get_viewport(manager, surface);
        expected = WP_VIEWPORTER_ERROR_VIEWPORT_EXISTS;
        expected_interface = "wp_viewporter";
    } else if (!strcmp(mode, "zero")) {
        wp_viewport_set_destination(viewport, 0, 100);
    } else {
        struct xdg_surface *xdg = xdg_wm_base_get_xdg_surface(shell, surface);
        xdg_surface_add_listener(xdg, &surface_listener, NULL);
        struct xdg_toplevel *top = xdg_surface_get_toplevel(xdg);
        xdg_toplevel_add_listener(top, &top_listener, NULL);
        xdg_toplevel_set_title(top, "Viewport fixture");
        wl_surface_commit(surface);
        while (!configured && wl_display_dispatch(display) >= 0) {}
        if (!configured) return 2;
        int fd = memfd_create("viewport-test", MFD_CLOEXEC);
        const int bytes = 100 * 100 * 4;
        if (fd < 0 || ftruncate(fd, bytes)) return 2;
        uint32_t *pixels = mmap(NULL, bytes, PROT_READ | PROT_WRITE, MAP_SHARED, fd, 0);
        if (pixels == MAP_FAILED) return 2;
        for (int y = 0; y < 100; y++)
            for (int x = 0; x < 100; x++) pixels[y * 100 + x] = x < 50 ? 0xffff0000 : 0xff0000ff;
        struct wl_shm_pool *pool = wl_shm_create_pool(shm, fd, bytes);
        struct wl_buffer *buffer = wl_shm_pool_create_buffer(pool, 0, 100, 100, 400, WL_SHM_FORMAT_XRGB8888);
        wl_shm_pool_destroy(pool); munmap(pixels, bytes); close(fd);
        int source_x = !strcmp(mode, "outside") ? 80 : 50;
        wp_viewport_set_source(viewport, wl_fixed_from_int(source_x), 0, wl_fixed_from_int(50), wl_fixed_from_int(100));
        wp_viewport_set_destination(viewport, 200, 120);
        if (!strcmp(mode, "destroy")) wp_viewport_destroy(viewport);
        wl_surface_attach(surface, buffer, 0, 0);
        wl_surface_damage(surface, 0, 0, 200, 120);
        wl_surface_commit(surface);
        expected = WP_VIEWPORT_ERROR_OUT_OF_BUFFER;
        if (!strcmp(mode, "valid") || !strcmp(mode, "destroy")) {
            while (wl_display_dispatch(display) >= 0) {}
            return 1;
        }
    }
    while (wl_display_roundtrip(display) >= 0) {}
    const struct wl_interface *interface = NULL;
    uint32_t object_id = 0;
    uint32_t code = wl_display_get_protocol_error(display, &interface, &object_id);
    int ok = wl_display_get_error(display) == EPROTO && interface &&
             !strcmp(interface->name, expected_interface) && code == expected;
    wl_display_disconnect(display);
    return ok ? 0 : 1;
}

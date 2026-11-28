#define _GNU_SOURCE
/* Adversarial screencopy client: real wire requests, isolated subprocess. */
#include <wayland-client.h>
#include <sys/mman.h>
#include <unistd.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include "screencopy-client.h"
static struct wl_display *display;
static struct wl_shm *shm;
static struct wl_output *output;
static struct zwlr_screencopy_manager_v1 *manager;
static const char *mode;
static int finished, unexpectedly_ready;
static void buffer(void *data,struct zwlr_screencopy_frame_v1 *frame,uint32_t format,uint32_t w,uint32_t h,uint32_t stride) {
    (void)data;
    uint64_t bytes=(uint64_t)stride*h;
    if(!w || !h || bytes>64*1024*1024)exit(2);
    int fd=memfd_create("kerf-capture-test",MFD_CLOEXEC);
    if(fd<0 || ftruncate(fd,(off_t)bytes))exit(2);
    struct wl_shm_pool *pool=wl_shm_create_pool(shm,fd,(int)bytes);
    int invalid=!strcmp(mode,"invalid");
    struct wl_buffer *buf=wl_shm_pool_create_buffer(pool,0,invalid?1:(int)w,invalid?1:(int)h,invalid?4:(int)stride,format);
    if(!strcmp(mode,"truncate") && ftruncate(fd,0))exit(2);
    zwlr_screencopy_frame_v1_copy(frame,buf);
    if(!strcmp(mode,"double"))zwlr_screencopy_frame_v1_copy(frame,buf);
    close(fd);
}
static void flags(void *d,struct zwlr_screencopy_frame_v1 *f,uint32_t flags){(void)d;(void)f;(void)flags;}
static void ready(void *d,struct zwlr_screencopy_frame_v1 *f,uint32_t hi,uint32_t lo,uint32_t ns){(void)d;(void)f;(void)hi;(void)lo;(void)ns;unexpectedly_ready=1;finished=1;}
static void failed(void *d,struct zwlr_screencopy_frame_v1 *f){(void)d;(void)f;finished=1;}
static const struct zwlr_screencopy_frame_v1_listener listener={.buffer=buffer,.flags=flags,.ready=ready,.failed=failed};
static void global(void *d,struct wl_registry *registry,uint32_t name,const char *interface,uint32_t version){
    (void)d;(void)version;
    if(!strcmp(interface,"wl_shm"))shm=wl_registry_bind(registry,name,&wl_shm_interface,1);
    else if(!strcmp(interface,"wl_output") && !output)output=wl_registry_bind(registry,name,&wl_output_interface,1);
    else if(!strcmp(interface,"zwlr_screencopy_manager_v1"))manager=wl_registry_bind(registry,name,&zwlr_screencopy_manager_v1_interface,1);
}
static void removed(void*d,struct wl_registry*r,uint32_t name){(void)d;(void)r;(void)name;}
static const struct wl_registry_listener registry_listener={global,removed};
int main(int argc,char **argv){
    if(argc!=2)return 2;
    mode=argv[1];
    display=wl_display_connect(NULL);if(!display)return 2;
    struct wl_registry *registry=wl_display_get_registry(display);
    wl_registry_add_listener(registry,&registry_listener,NULL);
    if(wl_display_roundtrip(display)<0 || !shm || !output || !manager)return 2;
    struct zwlr_screencopy_frame_v1 *frame=zwlr_screencopy_manager_v1_capture_output(manager,0,output);
    zwlr_screencopy_frame_v1_add_listener(frame,&listener,NULL);
    while(!finished && wl_display_dispatch(display)>=0){}
    int error=wl_display_get_error(display);
    wl_display_disconnect(display);
    return unexpectedly_ready || (!finished && !error) ? 1 : 0;
}

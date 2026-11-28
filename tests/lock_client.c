#define _GNU_SOURCE
/* Test locker only: deliberately no authentication. Never install as a locker. */
#include <wayland-client.h>
#include <sys/mman.h>
#include <unistd.h>
#include <poll.h>
#include <signal.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include "session-lock-client.h"
static struct wl_display *display;
static struct wl_compositor *compositor;
static struct wl_shm *shm;
static struct wl_output *output;
static struct ext_session_lock_manager_v1 *manager;
static struct ext_session_lock_v1 *lock;
static struct wl_surface *surface;
static struct wl_buffer *buffer;
static FILE *logfile;
static int confirmed,finished,attack;
static volatile sig_atomic_t unlock_requested;
static void log_event(const char *event){fprintf(logfile,"%s\n",event);fflush(logfile);}
static void unlock_signal(int signal){(void)signal;unlock_requested=1;}
static void keymap(void*d,struct wl_keyboard*k,uint32_t format,int fd,uint32_t size){(void)d;(void)k;(void)format;(void)size;close(fd);}
static void enter(void*d,struct wl_keyboard*k,uint32_t serial,struct wl_surface*s,struct wl_array*keys){(void)d;(void)k;(void)serial;(void)s;(void)keys;}
static void leave(void*d,struct wl_keyboard*k,uint32_t serial,struct wl_surface*s){(void)d;(void)k;(void)serial;(void)s;}
static void key(void*d,struct wl_keyboard*k,uint32_t serial,uint32_t time,uint32_t key,uint32_t state){(void)d;(void)k;(void)serial;(void)time;(void)key;if(state)log_event("key");}
static void modifiers(void*d,struct wl_keyboard*k,uint32_t serial,uint32_t a,uint32_t b,uint32_t c,uint32_t group){(void)d;(void)k;(void)serial;(void)a;(void)b;(void)c;(void)group;}
static void repeat(void*d,struct wl_keyboard*k,int32_t rate,int32_t delay){(void)d;(void)k;(void)rate;(void)delay;}
static const struct wl_keyboard_listener keyboard_listener={keymap,enter,leave,key,modifiers,repeat};
static void configure(void *data,struct ext_session_lock_surface_v1 *lock_surface,uint32_t serial,uint32_t w,uint32_t h){
    (void)data;uint64_t bytes=(uint64_t)w*h*4;
    if(!w || !h || bytes>64*1024*1024)exit(2);
    int fd=memfd_create("kerf-test-lock",MFD_CLOEXEC);if(fd<0 || ftruncate(fd,(off_t)bytes))exit(2);
    uint32_t *pixels=mmap(NULL,(size_t)bytes,PROT_READ|PROT_WRITE,MAP_SHARED,fd,0);if(pixels==MAP_FAILED)exit(2);
    for(uint64_t i=0;i<(uint64_t)w*h;i++)pixels[i]=0xff800080;
    struct wl_shm_pool *pool=wl_shm_create_pool(shm,fd,(int)bytes);
    if(buffer)wl_buffer_destroy(buffer);
    buffer=wl_shm_pool_create_buffer(pool,0,(int)w,(int)h,(int)w*4,WL_SHM_FORMAT_XRGB8888);
    wl_shm_pool_destroy(pool);munmap(pixels,(size_t)bytes);close(fd);
    ext_session_lock_surface_v1_ack_configure(lock_surface,serial);
    wl_surface_attach(surface,buffer,0,0);wl_surface_damage(surface,0,0,(int)w,(int)h);wl_surface_commit(surface);
    log_event("configured");
}
static const struct ext_session_lock_surface_v1_listener surface_listener={configure};
static void locked(void *data,struct ext_session_lock_v1 *resource){
    (void)data;confirmed=1;log_event("locked");
    surface=wl_compositor_create_surface(compositor);
    struct ext_session_lock_surface_v1 *lock_surface=ext_session_lock_v1_get_lock_surface(resource,surface,output);
    ext_session_lock_surface_v1_add_listener(lock_surface,&surface_listener,NULL);
}
static void rejected(void *data,struct ext_session_lock_v1 *resource){(void)data;(void)resource;finished=1;log_event("rejected");}
static const struct ext_session_lock_v1_listener lock_listener={locked,rejected};
static void global(void*d,struct wl_registry*r,uint32_t name,const char *interface,uint32_t version){
    (void)d;
    if(!strcmp(interface,"wl_compositor"))compositor=wl_registry_bind(r,name,&wl_compositor_interface,4);
    else if(!strcmp(interface,"wl_shm"))shm=wl_registry_bind(r,name,&wl_shm_interface,1);
    else if(!strcmp(interface,"wl_output") && !output)output=wl_registry_bind(r,name,&wl_output_interface,1);
    else if(!strcmp(interface,"ext_session_lock_manager_v1"))manager=wl_registry_bind(r,name,&ext_session_lock_manager_v1_interface,1);
    else if(!strcmp(interface,"wl_seat")){
        struct wl_seat *seat=wl_registry_bind(r,name,&wl_seat_interface,version<5?version:5);
        struct wl_keyboard *keyboard=wl_seat_get_keyboard(seat);wl_keyboard_add_listener(keyboard,&keyboard_listener,NULL);
    }
}
static void removed(void*d,struct wl_registry*r,uint32_t name){(void)d;(void)r;(void)name;}
static const struct wl_registry_listener registry_listener={global,removed};
int main(int argc,char **argv){
    if(argc!=3)return 2;
    attack=!strcmp(argv[1],"attack");logfile=fopen(argv[2],"w");if(!logfile)return 2;
    display=wl_display_connect(NULL);if(!display)return 2;
    struct wl_registry *registry=wl_display_get_registry(display);wl_registry_add_listener(registry,&registry_listener,NULL);
    if(wl_display_roundtrip(display)<0 || !manager || !compositor || !shm || !output)return 2;
    lock=ext_session_lock_manager_v1_lock(manager);ext_session_lock_v1_add_listener(lock,&lock_listener,NULL);
    if(attack){ext_session_lock_v1_unlock_and_destroy(lock);wl_display_roundtrip(display);int error=wl_display_get_error(display);wl_display_disconnect(display);return error?0:1;}
    signal(SIGUSR1,unlock_signal);
    while(!finished){
        if(unlock_requested && confirmed){ext_session_lock_v1_unlock_and_destroy(lock);wl_display_roundtrip(display);log_event("unlocked");wl_display_disconnect(display);fclose(logfile);return 0;}
        if(wl_display_dispatch_pending(display)<0)break;
        wl_display_flush(display);struct pollfd descriptor={wl_display_get_fd(display),POLLIN,0};
        if(poll(&descriptor,1,100)>0 && wl_display_dispatch(display)<0)break;
    }
    wl_display_disconnect(display);fclose(logfile);return 2;
}

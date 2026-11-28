#!/usr/bin/python3
"""Real GTK3 protocol fixture. Used only by desktop_smoke.py, not by Kerf."""
import argparse
from pathlib import Path
import gi
gi.require_version('Gtk', '3.0')
from gi.repository import Gtk, Gdk, GLib
p=argparse.ArgumentParser()
p.add_argument('--log', type=Path, required=True)
p.add_argument('--panel', action='store_true')
p.add_argument('--exclusive', action='store_true')
p.add_argument('--maximized', action='store_true')
a=p.parse_args()
def record(event):
    with a.log.open('a') as f: f.write(event+'\n')
w=Gtk.Window(title='Kerf protocol fixture')
w.connect('destroy', Gtk.main_quit)
if a.panel:
    gi.require_version('GtkLayerShell','0.1')
    from gi.repository import GtkLayerShell
    GtkLayerShell.init_for_window(w)
    GtkLayerShell.set_layer(w,GtkLayerShell.Layer.OVERLAY if a.exclusive else GtkLayerShell.Layer.TOP)
    if a.exclusive:
        GtkLayerShell.set_keyboard_mode(w,GtkLayerShell.KeyboardMode.EXCLUSIVE)
        def key(_,event):
            record('key:'+Gdk.keyval_name(event.keyval))
            if event.keyval==Gdk.KEY_Escape:w.destroy()
            return True
        w.connect('key-press-event',key)
    for edge in [GtkLayerShell.Edge.TOP,GtkLayerShell.Edge.LEFT,GtkLayerShell.Edge.RIGHT]:
        GtkLayerShell.set_anchor(w,edge,True)
    GtkLayerShell.set_exclusive_zone(w,48)
    w.set_size_request(-1,48)
    box=Gtk.EventBox()
    provider=Gtk.CssProvider(); provider.load_from_data(b'* {background-color: #0000ff;}')
    box.get_style_context().add_provider(provider,Gtk.STYLE_PROVIDER_PRIORITY_APPLICATION)
    box.add(Gtk.Label(label='KERF TEST PANEL'))
    w.add(box)
else:
    w.set_decorated(False)
    w.set_default_size(400,360)
    grid=Gtk.Grid(); grid.set_row_homogeneous(True);grid.set_column_homogeneous(True)
    w.add(grid)
    menu=Gtk.Menu()
    item=Gtk.MenuItem(label='Choose this item')
    item.connect('activate',lambda _:record('menu-selected'))
    menu.append(item);menu.show_all()
    menu.connect('deactivate',lambda _:record('popup-dismissed'))
    popup=Gtk.Button(label='Popup')
    def open_menu(button,event):
        if event.button==1:
            menu.popup_at_widget(button,Gdk.Gravity.SOUTH_WEST,Gdk.Gravity.NORTH_WEST,event)
            record('popup-opened')
            return True
        return False
    popup.connect('button-press-event',open_menu)
    grid.attach(popup,0,0,2,1)
    def copy(_):
        Gtk.Clipboard.get(Gdk.SELECTION_CLIPBOARD).set_text('kerf-clipboard',-1)
        Gtk.Clipboard.get(Gdk.SELECTION_PRIMARY).set_text('kerf-primary',-1)
        record('copied')
    def paste(_):
        Gtk.Clipboard.get(Gdk.SELECTION_CLIPBOARD).request_text(lambda _,text:record('clipboard:'+str(text)))
        Gtk.Clipboard.get(Gdk.SELECTION_PRIMARY).request_text(lambda _,text:record('primary:'+str(text)))
    copy_button=Gtk.Button(label='Copy');copy_button.connect('clicked',copy)
    paste_button=Gtk.Button(label='Paste');paste_button.connect('clicked',paste)
    grid.attach(copy_button,0,1,1,1);grid.attach(paste_button,1,1,1,1)
    source=Gtk.EventBox();source.add(Gtk.Label(label='Drag source'))
    dest=Gtk.EventBox();dest.add(Gtk.Label(label='Drop target'))
    targets=[Gtk.TargetEntry.new('UTF8_STRING',0,0)]
    source.drag_source_set(Gdk.ModifierType.BUTTON1_MASK,targets,Gdk.DragAction.COPY)
    source.connect('button-press-event',lambda *_:(record('source-pressed'),False)[1])
    source.connect('drag-data-get',lambda _,ctx,data,info,time:data.set_text('kerf-dnd',-1))
    source.connect('drag-begin',lambda *_:record('drag-started'))
    dest.drag_dest_set(Gtk.DestDefaults.ALL,targets,Gdk.DragAction.COPY)
    def received(_,ctx,x,y,data,info,time):
        record('dnd:'+str(data.get_text()));Gtk.drag_finish(ctx,True,False,time)
    dest.connect('drag-data-received',received)
    grid.attach(source,0,2,1,1);grid.attach(dest,1,2,1,1)
    resize=Gtk.Button(label='Resize NW')
    def resize_start(_,event):
        if event.button==1:
            w.begin_resize_drag(Gdk.WindowEdge.NORTH_WEST,event.button,int(event.x_root),int(event.y_root),event.time)
            return True
        return False
    resize.connect('button-press-event',resize_start)
    grid.attach(resize,0,3,1,1)
    label=Gtk.Label(label='Kerf tests');grid.attach(label,1,3,1,1)
    w.connect('size-allocate',lambda _,allocation:record(f'size:{allocation.width}x{allocation.height}'))
if a.maximized:w.maximize()
w.show_all()
GLib.idle_add(lambda:record('ready'))
Gtk.main()

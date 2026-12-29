"""Private helper. Keep the portal connection alive for the life of the stream."""
import os
import sys
import gi

gi.require_version("Gst", "1.0")
from gi.repository import Gio, GLib, Gst

V = GLib.Variant
bus = Gio.bus_get_sync(Gio.BusType.SESSION)
dest = "org.freedesktop.portal.Desktop"
path = "/org/freedesktop/portal/desktop"
iface = "org.freedesktop.portal.ScreenCast"
loop = GLib.MainLoop()


def request(method, signature, args, options):
    token = "fv" + os.urandom(8).hex()
    owner = bus.get_unique_name()[1:].replace(".", "_")
    reply = []

    def response(conn, sender, obj, interface, name, params):
        reply.extend(params.unpack())
        loop.quit()

    sub = bus.signal_subscribe(
        dest, "org.freedesktop.portal.Request", "Response",
        f"{path}/request/{owner}/{token}", None, Gio.DBusSignalFlags.NONE, response)
    options["handle_token"] = V("s", token)
    bus.call_sync(dest, path, iface, method, V(signature, (*args, options)),
                  None, Gio.DBusCallFlags.NONE, 15000)
    loop.run()
    bus.signal_unsubscribe(sub)
    if reply[0]:
        sys.exit("ScreenCast cancelled")
    return reply[1]


def prop(key):
    return bus.call_sync(
        dest, path, "org.freedesktop.DBus.Properties", "Get",
        V("(ss)", (iface, key)), None, Gio.DBusCallFlags.NONE, 5000).unpack()[0]


session = request("CreateSession", "(a{sv})", (), {
    "session_handle_token": V("s", "s" + os.urandom(8).hex())
})["session_handle"]
mode = 1 if sys.argv[2] == "hide" else 2
options = {"types": V("u", prop("AvailableSourceTypes") & 3)}
if prop("AvailableCursorModes") & mode:
    options["cursor_mode"] = V("u", mode)
request("SelectSources", "(oa{sv})", (session,), options)
node, info = request("Start", "(osa{sv})", (session, ""), {})["streams"][0]
result, fds = bus.call_with_unix_fd_list_sync(
    dest, path, iface, "OpenPipeWireRemote", V("(oa{sv})", (session, {})),
    None, Gio.DBusCallFlags.NONE, 5000, None)
remote = fds.get(result.unpack()[0])
Gst.init(None)
fps, preview, output = int(sys.argv[1]), int(sys.argv[3]), int(sys.argv[4])
pipeline = Gst.parse_launch(
    f"pipewiresrc fd={remote} path={node} always-copy=true provide-clock=false min-buffers=8 keepalive-time=50 do-timestamp=true ! queue ! "
    f"videoconvert ! video/x-raw,format=I420,pixel-aspect-ratio=1/1 ! videorate max-duplication-time=1000000000 skip-to-first=true ! video/x-raw,framerate={fps}/1 ! tee name=t "
    "t. ! queue max-size-buffers=3 ! "
    "y4menc ! fdsink fd=1 sync=false async=false "
    "t. ! queue leaky=downstream max-size-buffers=1 ! videorate drop-only=true ! "
    f"video/x-raw,framerate={preview}/1 ! videoscale add-borders=true ! videoconvert ! "
    f"video/x-raw,width=480,height=270,pixel-aspect-ratio=1/1,format=RGBA ! fdsink fd={output} sync=false async=false"
)
pipeline.use_clock(None)
pipeline.set_state(Gst.State.PLAYING)
msg = pipeline.get_bus().timed_pop_filtered(
    Gst.CLOCK_TIME_NONE, Gst.MessageType.ERROR | Gst.MessageType.EOS)
pipeline.set_state(Gst.State.NULL)
if msg.type == Gst.MessageType.ERROR:
    sys.exit(str(msg.parse_error()))

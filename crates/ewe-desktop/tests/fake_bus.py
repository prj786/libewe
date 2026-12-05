#!/usr/bin/env python3
"""A fake portal and notification server for tests/bus.rs, on a PRIVATE bus
(run under dbus-run-session; never the session's own bus).

- org.freedesktop.portal.Desktop: FileChooser.OpenFile / SaveFile answer on the
  request path derived from handle_token (uris from the request's title, or
  cancel when the title is "cancel"); OpenURI.OpenURI answers 0.
- org.freedesktop.Notifications: Notify returns 7 and, a moment later, emits
  ActivationToken(7, "tok") then ActionInvoked(7, <first action key>).
- org.freedesktop.FileManager1.ShowItems records nothing and returns.

Every call is appended to $FAKE_BUS_LOG as one JSON line.
"""
import json
import os
import sys

import dbus
import dbus.service
from dbus.mainloop.glib import DBusGMainLoop
from gi.repository import GLib

LOG = os.environ.get("FAKE_BUS_LOG", "/dev/null")


def log(**kw):
    with open(LOG, "a") as f:
        f.write(json.dumps(kw, default=str) + "\n")


class Request(dbus.service.Object):
    @dbus.service.signal("org.freedesktop.portal.Request", signature="ua{sv}")
    def Response(self, code, results):
        pass


class Portal(dbus.service.Object):
    def __init__(self, bus):
        super().__init__(bus, "/org/freedesktop/portal/desktop")
        self.bus = bus

    def _answer(self, sender, options, code, results):
        token = str(options.get("handle_token", "t"))
        path = "/org/freedesktop/portal/desktop/request/%s/%s" % (sender[1:].replace(".", "_"), token)
        req = Request(self.bus, path)
        GLib.timeout_add(50, lambda: (req.Response(dbus.UInt32(code), results), False)[1])
        return dbus.ObjectPath(path)

    @dbus.service.method("org.freedesktop.portal.FileChooser", in_signature="ssa{sv}", out_signature="o",
                         sender_keyword="sender")
    def OpenFile(self, parent, title, options, sender=None):
        log(call="OpenFile", title=title, options={k: str(v) for k, v in options.items()})
        if title == "cancel":
            return self._answer(sender, options, 1, {})
        uris = dbus.Array(["file:///tmp/picked%20one.txt", "file:///tmp/two.png"], signature="s")
        flt = dbus.Struct(("Pictures", dbus.Array([(dbus.UInt32(1), "image/*")], signature="(us)")), signature="sa(us)")
        return self._answer(sender, options, 0, {"uris": uris, "current_filter": flt})

    @dbus.service.method("org.freedesktop.portal.FileChooser", in_signature="ssa{sv}", out_signature="o",
                         sender_keyword="sender")
    def SaveFile(self, parent, title, options, sender=None):
        log(call="SaveFile", title=title, current_name=str(options.get("current_name", "")))
        uris = dbus.Array(["file:///tmp/" + str(options.get("current_name", "x"))], signature="s")
        return self._answer(sender, options, 0, {"uris": uris})

    @dbus.service.method("org.freedesktop.portal.OpenURI", in_signature="ssa{sv}", out_signature="o",
                         sender_keyword="sender")
    def OpenURI(self, parent, uri, options, sender=None):
        log(call="OpenURI", uri=uri, ask=bool(options.get("ask", False)))
        return self._answer(sender, options, 0, {})


class Notifications(dbus.service.Object):
    @dbus.service.method("org.freedesktop.Notifications", in_signature="susssasa{sv}i", out_signature="u")
    def Notify(self, app, replaces, icon, summary, body, actions, hints, timeout):
        log(call="Notify", app=app, summary=summary, body=body, actions=list(actions),
            hints={k: str(v) for k, v in hints.items()}, timeout=int(timeout))
        key = str(actions[0]) if actions else "default"

        def fire():
            self.ActivationToken(dbus.UInt32(7), "tok")
            self.ActionInvoked(dbus.UInt32(7), key)
            # someone else's notification: must not reach the app
            self.ActionInvoked(dbus.UInt32(99), "other")
            return False

        GLib.timeout_add(100, fire)
        return dbus.UInt32(7)

    @dbus.service.method("org.freedesktop.Notifications", in_signature="u", out_signature="")
    def CloseNotification(self, nid):
        log(call="CloseNotification", id=int(nid))
        self.NotificationClosed(dbus.UInt32(nid), dbus.UInt32(3))

    @dbus.service.method("org.freedesktop.Notifications", in_signature="", out_signature="as")
    def GetCapabilities(self):
        return ["actions", "body"]

    @dbus.service.signal("org.freedesktop.Notifications", signature="us")
    def ActionInvoked(self, nid, key):
        pass

    @dbus.service.signal("org.freedesktop.Notifications", signature="uu")
    def NotificationClosed(self, nid, reason):
        pass

    @dbus.service.signal("org.freedesktop.Notifications", signature="us")
    def ActivationToken(self, nid, token):
        pass


class FileManager(dbus.service.Object):
    @dbus.service.method("org.freedesktop.FileManager1", in_signature="ass", out_signature="")
    def ShowItems(self, uris, startup):
        log(call="ShowItems", uris=list(uris))


def main():
    DBusGMainLoop(set_as_default=True)
    bus = dbus.SessionBus()
    names = [dbus.service.BusName(n, bus) for n in (
        "org.freedesktop.portal.Desktop", "org.freedesktop.Notifications", "org.freedesktop.FileManager1")]
    Portal(bus)
    Notifications(bus, "/org/freedesktop/Notifications")
    FileManager(bus, "/org/freedesktop/FileManager1")
    print("ready", flush=True)
    sys.stdout.flush()
    _ = names
    GLib.MainLoop().run()


if __name__ == "__main__":
    main()

// The rules of the phone's background watching that need no phone (EXPERIMENTAL, F-MOB-122, F-MOB-123): reading what the computer's summary says, deciding
// which notices to raise and which to take down, the words, the list of watched computers kept on the phone, and the waiting between two tries. Plain
// Java with no Android class, so dist/mobile/build-apk.sh runs WatchTest before the package is built. WatchService is the Android side.
package org.iyakki.mobile;

import java.util.ArrayList;
import java.util.LinkedHashSet;
import java.util.List;
import java.util.Set;

final class Watch {
    private Watch() {
    }

    /** What the person reads before switching it on for one computer. Shown in the app, in this wording. */
    static final String CONSENT = "Watching keeps this phone connected to this computer in the background so it can tell you when an agent needs you. "
            + "A small notification stays on the phone while it is on, and it uses some battery and data. It is off until you switch it on, per computer, "
            + "and you can switch it off at any time. A notice names the workspace and the title only, never what an agent said. "
            + "Android will ask once whether this app may show notifications.";

    static final int MAX_ITEMS = 20;
    static final int MAX_WATCHED = 8;

    static final class Item {
        final String id, ws, title, kind;

        Item(String id, String ws, String title, String kind) {
            this.id = id;
            this.ws = ws;
            this.title = title;
            this.kind = kind;
        }

        /** Only a question can be answered from a notice: an approval or a block is decided on the computer or in the app. */
        boolean canReply() {
            return "question".equals(kind);
        }
    }

    static final class Summary {
        long now;
        int count;
        final List<Item> items = new ArrayList<Item>();
    }

    static String unesc(String s) {
        StringBuilder o = new StringBuilder();
        for (int i = 0; i < s.length(); i++) {
            char c = s.charAt(i);
            if (c != '\\' || i + 1 >= s.length()) {
                o.append(c);
                continue;
            }
            char n = s.charAt(++i);
            o.append(n == 't' ? '\t' : n == 'n' ? '\n' : n);
        }
        return o.toString();
    }

    /** Read the text the page hands over (`NOW TAB COUNT`, then an agent a line). Anything that is not in that form gives null. */
    static Summary parse(String text) {
        if (text == null || text.length() > 64 * 1024) {
            return null;
        }
        String[] lines = text.split("\n", -1);
        String[] head = lines[0].split("\t", -1);
        Summary s = new Summary();
        try {
            s.now = Long.parseLong(head[0]);
            s.count = Integer.parseInt(head[1]);
        } catch (RuntimeException e) {
            return null;
        }
        for (int i = 1; i < lines.length && s.items.size() < MAX_ITEMS; i++) {
            String[] c = lines[i].split("\t", -1);
            if (c.length < 4 || !safeId(unesc(c[0]))) {
                continue;
            }
            String kind = unesc(c[3]);
            s.items.add(new Item(unesc(c[0]), clean(unesc(c[1]), 60), clean(unesc(c[2]), 120), "approval".equals(kind) || "blocked".equals(kind) ? kind : "question"));
        }
        return s;
    }

    /** One line of the state the page reads: address, fingerprint, state, and the count the watcher last heard (left out when none, bounded to 999). */
    static String stateLine(String addr, String pin, String state, int count) {
        String line = addr + "\t" + pin + "\t" + state;
        return count < 0 ? line : line + "\t" + Math.min(999, count);
    }

    static boolean safeId(String id) {
        return id.matches("[A-Za-z0-9_-]{1,64}");
    }

    /** No control characters and a bound: a title is what a stranger might have written into an agent's goal. */
    static String clean(String s, int max) {
        StringBuilder o = new StringBuilder();
        for (int i = 0; i < s.length() && o.length() < max; i++) {
            char c = s.charAt(i);
            o.append(c < 0x20 || c == 0x7f ? ' ' : c);
        }
        return o.toString().trim();
    }

    static final class Diff {
        final List<Item> raise = new ArrayList<Item>();
        final List<String> cancel = new ArrayList<String>();
        /** The count to tell when there are more waiting than titles. */
        int more;
    }

    /**
     * What to do with a new summary given the ids already raised (`notified` is updated): a notice for every agent that waits and was not raised yet,
     * and the ids whose notice goes away because the agent does not wait any more. The same agent is never raised twice; one that stopped waiting and
     * waits again is raised again.
     */
    static Diff diff(Set<String> notified, Summary s) {
        Diff d = new Diff();
        Set<String> now = new LinkedHashSet<String>();
        for (Item i : s.items) {
            now.add(i.id);
            if (!notified.contains(i.id)) {
                d.raise.add(i);
            }
        }
        for (String id : new ArrayList<String>(notified)) {
            if (!now.contains(id)) {
                d.cancel.add(id);
            }
        }
        notified.removeAll(d.cancel);
        notified.addAll(now);
        d.more = Math.max(0, s.count - s.items.size());
        return d;
    }

    /** The notice's title and text. The lock screen shows `publicLine` only. */
    static final String CHANNEL_WAITING_NAME = "Agents waiting";
    static final String PUBLIC_LINE = "An agent needs you";

    static String title(Item i) {
        return PUBLIC_LINE + ": " + i.ws + "/" + i.title;
    }

    static String moreLine(int more) {
        return more + " more agent" + (more == 1 ? " needs" : "s need") + " you";
    }

    static String ongoing(int computers, int watching) {
        if (computers == 0) {
            return "IYAKKI is not watching any computer";
        }
        return "IYAKKI is watching " + watching + " computer" + (watching == 1 ? "" : "s") + (watching < computers ? " (" + (computers - watching) + " reconnecting)" : "");
    }

    /** The milliseconds to wait before the next try after `attempt` failures in a row (0 for the first): 5 s doubling up to 5 min. */
    static long backoffMs(int attempt) {
        long ms = 5000L;
        for (int i = 0; i < attempt && ms < 300000L; i++) {
            ms *= 2;
        }
        return Math.min(ms, 300000L);
    }

    // ------------------------------------------------------------------------------------------------ the list kept on the phone

    static final class Entry {
        final String addr, pin, name, base;

        Entry(String addr, String pin, String name, String base) {
            this.addr = addr;
            this.pin = pin;
            this.name = name;
            this.base = base;
        }

        String key() {
            return addr + "|" + pin;
        }
    }

    private static String field(String s) {
        return s.replace("\\", "\\\\").replace("\t", "\\t").replace("\n", "\\n");
    }

    static String encode(List<Entry> l) {
        StringBuilder o = new StringBuilder();
        for (Entry e : l) {
            o.append(field(e.addr)).append('\t').append(field(e.pin)).append('\t').append(field(e.name)).append('\t').append(field(e.base)).append('\n');
        }
        return o.toString();
    }

    static List<Entry> decode(String text) {
        List<Entry> l = new ArrayList<Entry>();
        if (text == null) {
            return l;
        }
        for (String line : text.split("\n")) {
            String[] c = line.split("\t", -1);
            if (c.length == 4 && l.size() < MAX_WATCHED) {
                Entry e = new Entry(unesc(c[0]), unesc(c[1]), unesc(c[2]), unesc(c[3]));
                if (okAddr(e.addr) && (e.pin.isEmpty() || e.pin.matches("[0-9a-f]{64}")) && e.base.startsWith("https://" + e.addr + "/connect")) {
                    l.add(e);
                }
            }
        }
        return l;
    }

    static boolean okAddr(String a) {
        return a != null && a.matches("[A-Za-z0-9.\\-\\[\\]:]{1,100}");
    }

    static List<Entry> with(List<Entry> l, Entry e) {
        List<Entry> o = without(l, e.addr, e.pin);
        if (o.size() < MAX_WATCHED) {
            o.add(e);
        }
        return o;
    }

    static List<Entry> without(List<Entry> l, String addr, String pin) {
        List<Entry> o = new ArrayList<Entry>();
        for (Entry x : l) {
            if (!(x.addr.equals(addr) && x.pin.equals(pin))) {
                o.add(x);
            }
        }
        return o;
    }

    /** The address the hidden page is loaded from (through the relay on this phone): the same page, asked to only watch. */
    static String pageUrl(int localPort, String pin) {
        return "http://127.0.0.1:" + localPort + "/connect?" + (pin.isEmpty() ? "" : "pin=" + pin + "&") + "watch=1";
    }
}

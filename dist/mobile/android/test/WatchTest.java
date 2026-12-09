// The rules of Watch with made-up summaries. Plain Java, no Android: run by dist/mobile/build-apk.sh before the package is built
//   javac -d OUT src/org/iyakki/mobile/Watch.java test/WatchTest.java && java -cp OUT org.iyakki.mobile.WatchTest
package org.iyakki.mobile;

import java.util.ArrayList;
import java.util.Arrays;
import java.util.LinkedHashSet;
import java.util.List;
import java.util.Set;

public final class WatchTest {
    private static int checks;

    private static void same(Object got, Object want, String what) {
        checks++;
        if (!String.valueOf(got).equals(String.valueOf(want))) {
            throw new AssertionError(what + ": got " + got + ", want " + want);
        }
    }

    private static String ids(List<Watch.Item> l) {
        StringBuilder o = new StringBuilder();
        for (Watch.Item i : l) {
            o.append(i.id).append(' ');
        }
        return o.toString().trim();
    }

    public static void main(String[] args) {
        // the state line the page reads carries the count the watcher last heard (F-MOB-28); none known is a line of three fields
        same(Watch.stateLine("mini.local:8443", "ab", "watching", 3), "mini.local:8443\tab\twatching\t3", "a state line with its count");
        same(Watch.stateLine("a:1", "", "connecting", -1), "a:1\t\tconnecting", "no count heard yet");
        same(Watch.stateLine("a:1", "", "watching", 5000), "a:1\t\twatching\t999", "a count is bounded");
        String text = "1000\t3\ntask-1\tshop\tAdd the checkout page\tapproval\ntask-4\tshop\tPick a colour\\tfor it\tquestion\ntask-5\tblog\tPublish\tblocked";
        Watch.Summary s = Watch.parse(text);
        same(s.now + " " + s.count + " " + s.items.size(), "1000 3 3", "the summary is read");
        same(s.items.get(1).title, "Pick a colour for it", "an escaped tab inside a title becomes a space");
        same(s.items.get(0).canReply() + " " + s.items.get(1).canReply() + " " + s.items.get(2).canReply(), "false true false", "only a question can be answered from a notice");
        same(Watch.title(s.items.get(0)), "An agent needs you: shop/Add the checkout page", "the notice's title");
        // garbage is not a summary; a bad id is skipped; control characters and long titles are cut; an unknown kind is a question
        same(Watch.parse("x\ty"), null, "not numbers");
        same(Watch.parse(null), null, "nothing");
        Watch.Summary odd = Watch.parse("5\t2\nbad id;rm\tw\tt\tquestion\nok-1\tw\u0007x\t" + new String(new char[500]).replace('\0', 'a') + "\tweird");
        same(odd.items.size(), 1, "a run id with odd characters is dropped");
        same(odd.items.get(0).ws + "|" + odd.items.get(0).title.length() + "|" + odd.items.get(0).kind, "w x|120|question", "cleaned and bounded");
        // the diff: raise what is new, cancel what is gone, never raise one twice, raise again when it waits again
        Set<String> seen = new LinkedHashSet<String>();
        Watch.Diff d = Watch.diff(seen, s);
        same(ids(d.raise) + " / " + d.cancel, "task-1 task-4 task-5 / []", "all three are new");
        d = Watch.diff(seen, s);
        same(ids(d.raise) + " / " + d.cancel, " / []", "nothing new the second time");
        d = Watch.diff(seen, Watch.parse("1100\t1\ntask-4\tshop\tPick a colour\tquestion"));
        same(ids(d.raise) + " / " + d.cancel, " / [task-1, task-5]", "answered ones go away");
        d = Watch.diff(seen, Watch.parse("1200\t1\ntask-1\tshop\tAdd the checkout page\tapproval"));
        same(ids(d.raise) + " / " + d.cancel, "task-1 / [task-4]", "one that waits again is raised again");
        d = Watch.diff(seen, Watch.parse("1300\t45\ntask-1\tshop\tAdd the checkout page\tapproval"));
        same(d.more, 44, "more waiting than titles");
        same(Watch.moreLine(1) + " | " + Watch.moreLine(44), "1 more agent needs you | 44 more agents need you", "the words");
        // the ongoing line and the waiting between tries
        same(Watch.ongoing(0, 0), "IYAKKI is not watching any computer", "none");
        same(Watch.ongoing(1, 1), "IYAKKI is watching 1 computer", "one");
        same(Watch.ongoing(3, 2), "IYAKKI is watching 2 computers (1 reconnecting)", "some");
        same(Watch.backoffMs(0) + " " + Watch.backoffMs(1) + " " + Watch.backoffMs(3) + " " + Watch.backoffMs(30), "5000 10000 40000 300000", "backoff doubles and stops at five minutes");
        // the list kept on the phone: round trip with odd characters, bounds, a bad row is dropped
        String pin = "ab".repeat(32);
        List<Watch.Entry> l = new ArrayList<Watch.Entry>();
        l = Watch.with(l, new Watch.Entry("10.0.0.5:8443", pin, "Mac\tmini", "https://10.0.0.5:8443/connect"));
        l = Watch.with(l, new Watch.Entry("host.local:8443", "", "Lenovo", "https://host.local:8443/connect"));
        l = Watch.with(l, new Watch.Entry("10.0.0.5:8443", pin, "Mac mini 2", "https://10.0.0.5:8443/connect"));
        same(l.size() + " " + l.get(1).name, "2 Mac mini 2", "the same computer is kept once, the newest name");
        List<Watch.Entry> back = Watch.decode(Watch.encode(l));
        same(back.size() + " " + back.get(0).name + " " + back.get(1).key(), "2 Lenovo 10.0.0.5:8443|" + pin, "kept and read back, the newest last");
        same(Watch.decode("a b\t\tx\thttps://evil/connect\n").size(), 0, "a bad address is dropped");
        same(Watch.decode("10.0.0.5:8443\t\tx\thttps://other.example/connect\n").size(), 0, "a page that is not the computer's is dropped");
        same(Watch.decode("10.0.0.5:8443\tnothex\tx\thttps://10.0.0.5:8443/connect\n").size(), 0, "a bad pin is dropped");
        same(Watch.without(l, "host.local:8443", "").size(), 1, "taken out");
        List<Watch.Entry> many = new ArrayList<Watch.Entry>();
        for (int i = 0; i < 20; i++) {
            many = Watch.with(many, new Watch.Entry("h" + i + ":1", "", "n", "https://h" + i + ":1/connect"));
        }
        same(many.size(), Watch.MAX_WATCHED, "bounded");
        same(Watch.pageUrl(41000, pin), "http://127.0.0.1:41000/connect?pin=" + pin + "&watch=1", "the hidden page");
        same(Watch.pageUrl(41000, ""), "http://127.0.0.1:41000/connect?watch=1", "no pin");
        same(Watch.CONSENT.contains("battery") && Watch.CONSENT.contains("off until you switch it on") && Watch.CONSENT.contains("never what an agent said"), true, "the consent says battery, opt-in and no conversation");
        System.out.println("WatchTest: " + checks + " checks passed");
    }
}

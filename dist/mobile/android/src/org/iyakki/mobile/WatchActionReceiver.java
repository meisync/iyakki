// The buttons of a notice (Reply typed in the notice, Snooze 1 h): handed to the running service of this app. Not exported: only this app's own notices carry it.
package org.iyakki.mobile;

import android.app.RemoteInput;
import android.content.BroadcastReceiver;
import android.content.Context;
import android.content.Intent;
import android.os.Bundle;

public final class WatchActionReceiver extends BroadcastReceiver {
    @Override
    public void onReceive(Context context, Intent intent) {
        WatchService s = WatchService.instance;
        String key = intent.getStringExtra("key");
        String run = intent.getStringExtra("run");
        if (s == null || key == null || run == null) {
            return;
        }
        if ("reply".equals(intent.getAction())) {
            Bundle in = RemoteInput.getResultsFromIntent(intent);
            CharSequence text = in == null ? null : in.getCharSequence("reply");
            // a reply is words for the agent: bounded here, and only ever an `agents.tell` (never an approval)
            s.act(key, run, "reply", text == null ? null : text.toString().substring(0, Math.min(text.length(), 2000)));
        } else if ("snooze".equals(intent.getAction())) {
            s.act(key, run, "snooze", null);
        }
    }
}

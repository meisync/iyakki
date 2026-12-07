// The phone's own radio player (EXPERIMENTAL; plan: docs/development/MOBILE-CLIENT-PLAN.md section 8): one station at a time, fetched by the
// phone straight from the station (https only), played by Android's own MediaPlayer, kept playing with the screen off as a foreground
// service with a notification, with Stop on the notification and on the lock screen (a media session). No library beside the platform.
// The service talks to nobody but the station; it stores nothing and logs nothing.
package org.iyakki.mobile;

import android.app.Notification;
import android.app.NotificationChannel;
import android.app.NotificationManager;
import android.app.PendingIntent;
import android.app.Service;
import android.content.Context;
import android.content.Intent;
import android.content.pm.ServiceInfo;
import android.media.AudioAttributes;
import android.media.AudioFocusRequest;
import android.media.AudioManager;
import android.media.MediaMetadata;
import android.media.MediaPlayer;
import android.media.session.MediaSession;
import android.media.session.PlaybackState;
import android.os.IBinder;
import android.os.PowerManager;

public final class RadioService extends Service {
    static final String PLAY = "org.iyakki.mobile.radio.PLAY";
    static final String STOP = "org.iyakki.mobile.radio.STOP";
    private static final String CHANNEL = "radio";
    private static final int NOTE = 1;

    /** Told on every change; the activity sets it while it lives. */
    interface Listener {
        void changed(String state, String name);
    }

    static volatile Listener listener;
    /** "stopped", "connecting", "playing" or "error", and the station it is about. */
    static volatile String state = "stopped";
    static volatile String station = "";

    private MediaPlayer player;
    private RadioRelay relay;
    /** The person's setting for the station on its way: true, not through a VPN when there is another network. */
    private boolean direct = true;
    private MediaSession session;
    private AudioFocusRequest focus;

    @Override
    public IBinder onBind(Intent intent) {
        return null;
    }

    @Override
    public int onStartCommand(Intent intent, int flags, int startId) {
        String action = intent == null ? null : intent.getAction();
        if (PLAY.equals(action)) {
            String name = intent.getStringExtra("name");
            String url = intent.getStringExtra("url");
            direct = intent.getBooleanExtra("direct", true);
            if (name != null && url != null && url.startsWith("https://")) {
                play(name, url);
                return START_NOT_STICKY;
            }
        }
        // Stop, or anything this service does not know: it must still show its notification once after startForegroundService
        quiet("stopped");
        return START_NOT_STICKY;
    }

    private void say(String newState, String name) {
        state = newState;
        station = "stopped".equals(newState) ? "" : name;
        Listener l = listener;
        if (l != null) {
            l.changed(newState, name);
        }
    }

    private void play(final String name, String url) {
        release();
        startForeground(NOTE, note(name, "Connecting"), ServiceInfo.FOREGROUND_SERVICE_TYPE_MEDIA_PLAYBACK);
        say("connecting", name);
        AudioAttributes attrs = new AudioAttributes.Builder().setUsage(AudioAttributes.USAGE_MEDIA).setContentType(AudioAttributes.CONTENT_TYPE_MUSIC).build();
        AudioManager am = (AudioManager) getSystemService(Context.AUDIO_SERVICE);
        focus = new AudioFocusRequest.Builder(AudioManager.AUDIOFOCUS_GAIN).setAudioAttributes(attrs).setOnAudioFocusChangeListener(new AudioManager.OnAudioFocusChangeListener() {
            @Override
            public void onAudioFocusChange(int change) {
                // a call or another player took the sound: the radio stops (a live stream has nothing to pause)
                if (change == AudioManager.AUDIOFOCUS_LOSS || change == AudioManager.AUDIOFOCUS_LOSS_TRANSIENT) {
                    quiet("stopped");
                }
            }
        }).build();
        if (am.requestAudioFocus(focus) != AudioManager.AUDIOFOCUS_REQUEST_GRANTED) {
            quiet("error");
            return;
        }
        session = new MediaSession(this, "iyakki-radio");
        session.setCallback(new MediaSession.Callback() {
            @Override
            public void onStop() {
                quiet("stopped");
            }

            @Override
            public void onPause() {
                quiet("stopped");
            }
        });
        session.setMetadata(new MediaMetadata.Builder().putString(MediaMetadata.METADATA_KEY_TITLE, name).putString(MediaMetadata.METADATA_KEY_ARTIST, "IYAKKI Radio").build());
        session.setPlaybackState(new PlaybackState.Builder().setActions(PlaybackState.ACTION_STOP | PlaybackState.ACTION_PAUSE).setState(PlaybackState.STATE_BUFFERING, PlaybackState.PLAYBACK_POSITION_UNKNOWN, 1f).build());
        session.setActive(true);
        final MediaPlayer p = new MediaPlayer();
        player = p;
        try {
            p.setAudioAttributes(attrs);
            p.setWakeMode(this, PowerManager.PARTIAL_WAKE_LOCK);
            // the player is given an address on this phone; the relay fetches the station over the network the person chose (direct or
            // following the VPN), which the player itself cannot choose
            relay = new RadioRelay(this, url, direct);
            p.setDataSource(relay.localUrl());
            p.setOnPreparedListener(new MediaPlayer.OnPreparedListener() {
                @Override
                public void onPrepared(MediaPlayer mp) {
                    if (player != p) {
                        return;
                    }
                    mp.start();
                    session.setPlaybackState(new PlaybackState.Builder().setActions(PlaybackState.ACTION_STOP | PlaybackState.ACTION_PAUSE).setState(PlaybackState.STATE_PLAYING, PlaybackState.PLAYBACK_POSITION_UNKNOWN, 1f).build());
                    ((NotificationManager) getSystemService(Context.NOTIFICATION_SERVICE)).notify(NOTE, note(name, "Playing"));
                    say("playing", name);
                }
            });
            p.setOnErrorListener(new MediaPlayer.OnErrorListener() {
                @Override
                public boolean onError(MediaPlayer mp, int what, int extra) {
                    if (player == p) {
                        quietAbout("error", name);
                    }
                    return true;
                }
            });
            p.setOnCompletionListener(new MediaPlayer.OnCompletionListener() {
                @Override
                public void onCompletion(MediaPlayer mp) {
                    // a live stream that ends was cut off by the station or the network
                    if (player == p) {
                        quietAbout("error", name);
                    }
                }
            });
            p.prepareAsync();
        } catch (java.io.IOException | RuntimeException e) {
            quietAbout("error", name);
        }
    }

    private Notification note(String name, String what) {
        NotificationManager nm = (NotificationManager) getSystemService(Context.NOTIFICATION_SERVICE);
        if (nm.getNotificationChannel(CHANNEL) == null) {
            NotificationChannel ch = new NotificationChannel(CHANNEL, "Radio", NotificationManager.IMPORTANCE_LOW);
            ch.setShowBadge(false);
            nm.createNotificationChannel(ch);
        }
        PendingIntent open = PendingIntent.getActivity(this, 0, new Intent(this, MainActivity.class).addFlags(Intent.FLAG_ACTIVITY_SINGLE_TOP), PendingIntent.FLAG_IMMUTABLE);
        PendingIntent stop = PendingIntent.getService(this, 1, new Intent(this, RadioService.class).setAction(STOP), PendingIntent.FLAG_IMMUTABLE);
        Notification.Builder b = new Notification.Builder(this, CHANNEL)
                .setSmallIcon(R.drawable.ic_radio)
                .setContentTitle(name)
                .setContentText(what + " · IYAKKI Radio")
                .setContentIntent(open)
                .setOngoing(true)
                .setVisibility(Notification.VISIBILITY_PUBLIC)
                .addAction(new Notification.Action.Builder(null, "Stop", stop).build());
        if (session != null) {
            b.setStyle(new Notification.MediaStyle().setMediaSession(session.getSessionToken()).setShowActionsInCompactView(0));
        }
        return b.build();
    }

    private void release() {
        MediaPlayer p = player;
        player = null;
        if (relay != null) {
            relay.stop();
            relay = null;
        }
        if (p != null) {
            try {
                p.reset();
                p.release();
            } catch (RuntimeException e) {
                // a player that is already gone
            }
        }
        if (session != null) {
            session.setActive(false);
            session.release();
            session = null;
        }
        if (focus != null) {
            ((AudioManager) getSystemService(Context.AUDIO_SERVICE)).abandonAudioFocusRequest(focus);
            focus = null;
        }
    }

    private void quiet(String newState) {
        quietAbout(newState, station);
    }

    /** Stop playing, take the notification away and say why. */
    private void quietAbout(String newState, String name) {
        // a service started with startForegroundService must show its notification once, even when it stops at once
        if ("stopped".equals(state) && player == null) {
            startForeground(NOTE, note(name == null || name.isEmpty() ? "Radio" : name, "Stopped"), ServiceInfo.FOREGROUND_SERVICE_TYPE_MEDIA_PLAYBACK);
        }
        release();
        say(newState, name == null ? "" : name);
        stopForeground(STOP_FOREGROUND_REMOVE);
        stopSelf();
    }

    @Override
    public void onDestroy() {
        release();
        if (!"error".equals(state)) {
            state = "stopped";
            station = "";
        }
        super.onDestroy();
    }
}

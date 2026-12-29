package org.rallycut.trial;

import android.content.*;
import android.media.MediaMetadataRetriever;
import android.net.Uri;
import android.os.*;
import android.provider.MediaStore;
import androidx.media3.common.*;
import androidx.media3.transformer.*;
import java.io.*;
import java.util.*;
import java.util.concurrent.Executor;
import org.json.*;

/** Main-looper transformer; only publish verified output on Android 10+. */
final class MovieExport implements Transformer.Listener {
    interface Callback {
        void progress(int percent);
        void done(String message);
    }
    private final Handler ui = new Handler(Looper.getMainLooper());
    private final ContentResolver resolver;
    private final Executor io;
    private final Callback callback;
    private final Context context;
    private Transformer transformer;
    private final File temp;
    private long expectedMs;
    private Uri input;
    private boolean copying, finished;
    private volatile boolean cancelled;

    MovieExport(Context context, Executor io, Callback callback) throws IOException {
        this.io=io;
        this.context=context;
        this.callback=callback;
        resolver=context.getContentResolver();
        temp=File.createTempFile("rally-", ".mp4", context.getCacheDir());
    }
    /** Media3 requires Transformer to be created and used on one application thread. */
    void start(Uri source, JSONArray segments) {
        ui.post(()->startOnUi(source,segments));
    }
    private void startOnUi(Uri source, JSONArray segments) {
        input=source;
        try {
            transformer=new Transformer.Builder(context).setVideoMimeType(MimeTypes.VIDEO_H264)
                .setAudioMimeType(MimeTypes.AUDIO_AAC).addListener(this).build();
            List<EditedMediaItem> items=new ArrayList<>();
            for(int i=0;i<segments.length();i++) {
                JSONObject segment=segments.getJSONObject(i);
                long start=Math.round(segment.getDouble("start")*1000);
                long end=Math.round(segment.getDouble("end")*1000);
                if(end<=start)throw new IOException("片段过短");
                expectedMs+=end-start;
                MediaItem item=new MediaItem.Builder().setUri(source).setClippingConfiguration(
                    new MediaItem.ClippingConfiguration.Builder().setStartPositionMs(start).setEndPositionMs(end).build()).build();
                items.add(new EditedMediaItem.Builder(item).build());
            }
            Composition composition=new Composition.Builder(new EditedMediaItemSequence.Builder(items).build()).build();
            transformer.start(composition,temp.getAbsolutePath());
            tick();
        } catch(Exception e){finish("导出失败："+e.getMessage());}
    }
    private void tick(){
        if(finished||copying)return;
        ProgressHolder holder=new ProgressHolder();
        if(transformer.getProgress(holder)==Transformer.PROGRESS_STATE_AVAILABLE)
            callback.progress(Math.min(99,holder.progress));
        ui.postDelayed(this::tick,250);
    }
    void cancel(){
        cancelled=true;
        ui.post(()->{
            if(finished)return;
            if(!copying){
                try { if(transformer!=null)transformer.cancel(); } finally { finish("已取消导出"); }
            }
        });
    }
    private void finish(String message){
        if(finished)return;
        finished=true;
        ui.removeCallbacksAndMessages(null);
        temp.delete();
        callback.done(message);
    }
    @Override public void onError(Composition c,ExportResult result,ExportException e){finish("导出失败："+e.getMessage());}
    @Override public void onCompleted(Composition c,ExportResult result){
        if(finished)return;
        copying=true;
        io.execute(()->{
            try {
                android.media.MediaExtractor source=new android.media.MediaExtractor();
                boolean audio=false;
                try (android.content.res.AssetFileDescriptor fd=resolver.openAssetFileDescriptor(input,"r")) {
                    if(fd==null)throw new IOException("无法检查原片音轨");
                    source.setDataSource(fd);
                    for(int i=0;i<source.getTrackCount();i++){
                        String mime=source.getTrackFormat(i).getString(android.media.MediaFormat.KEY_MIME);
                        if(mime!=null&&mime.startsWith("audio/"))audio=true;
                    }
                } finally {source.release();}
                publish(audio);
                ui.post(()->finish("已保存到相册 · Movies/RallyCut"));
            } catch(Exception e){ui.post(()->finish(cancelled?"已取消导出":"保存失败："+e.getMessage()));}
        });
    }
    private void publish(boolean audio) throws Exception {
        MediaMetadataRetriever check=new MediaMetadataRetriever();
        try {
            check.setDataSource(temp.getPath());
            long ms=Long.parseLong(check.extractMetadata(MediaMetadataRetriever.METADATA_KEY_DURATION));
            if(Math.abs(ms-expectedMs)>500 || check.extractMetadata(MediaMetadataRetriever.METADATA_KEY_HAS_VIDEO)==null
                || (audio && check.extractMetadata(MediaMetadataRetriever.METADATA_KEY_HAS_AUDIO)==null))
                throw new IOException("视频时长或音轨校验失败");
        } finally {check.release();}
        if(cancelled)throw new InterruptedException();
        ContentValues values=new ContentValues();
        values.put(MediaStore.Video.Media.DISPLAY_NAME,"RallyCut-"+System.currentTimeMillis()+".mp4");
        values.put(MediaStore.Video.Media.MIME_TYPE,"video/mp4");
        values.put(MediaStore.Video.Media.RELATIVE_PATH,"Movies/RallyCut");
        values.put(MediaStore.Video.Media.IS_PENDING,1);
        Uri dest=resolver.insert(MediaStore.Video.Media.EXTERNAL_CONTENT_URI,values);
        if(dest==null)throw new IOException("不能创建相册文件");
        boolean committed=false;
        try {
            try(InputStream in=new FileInputStream(temp);OutputStream out=resolver.openOutputStream(dest,"w")){
                byte[] buffer=new byte[262144];
                for(int n;(n=in.read(buffer))!=-1;){
                    if(cancelled)throw new InterruptedException();
                    out.write(buffer,0,n);
                }
            }
            values.clear();values.put(MediaStore.Video.Media.IS_PENDING,0);
            if(cancelled)throw new InterruptedException();
            if(resolver.update(dest,values,null,null)!=1)throw new IOException("无法发布视频");
            committed=true;
        } finally {if(!committed)resolver.delete(dest,null,null);}
    }
}

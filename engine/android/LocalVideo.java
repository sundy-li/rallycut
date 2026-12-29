package org.rallycut.engine;

import android.graphics.ImageFormat;
import android.graphics.Rect;
import android.media.Image;
import android.media.MediaCodec;
import android.media.MediaCodecInfo;
import android.media.MediaExtractor;
import android.media.MediaFormat;
import java.io.FileDescriptor;
import java.io.IOException;
import java.nio.ByteBuffer;
import java.nio.charset.StandardCharsets;

/** One local analysis on a worker thread. No URI/network permission or global session. */
public final class LocalVideo implements AutoCloseable {
    static { System.loadLibrary("rallycut_jni"); }
    private static native int verify(byte[] runtime, byte[] model);
    public static int verifyModel(String runtime, String model) {
        return verify(runtime == null ? null : runtime.getBytes(StandardCharsets.UTF_8), model.getBytes(StandardCharsets.UTF_8));
    }
    public enum Backend { CPU, NNAPI_STRICT }
    private static native long open(byte[] runtime, byte[] model, int backend);
    private static native int frame(long handle, double pts, int w, int h, int left, int top, int color,
            ByteBuffer y, int ys, int yp, ByteBuffer u, int us, int up, ByteBuffer v, int vs, int vp);
    private static native int tableBounds(long handle, double[] bounds);
    private static native int pcm(long handle, double pts, int rate, int channels, ByteBuffer data);
    private static native byte[] result(long handle, int operation, byte[] request);
    private static native void closeNative(long handle);
    private long handle;
    private boolean used;
    private static native long audioSession();
    private static native int finishAudio(long video,long audio);
    private volatile boolean cancelled;
    public interface Progress { void onFrame(long ptsUs, long durationUs); }
    public void cancel() { cancelled = true; }
    private void checkCancelled() throws InterruptedException {
        if (cancelled || Thread.currentThread().isInterrupted()) throw new InterruptedException("Analysis cancelled");
    }
    public LocalVideo(String runtime, String model) throws IOException {
        this(runtime,model,Backend.CPU);
    }
    public LocalVideo(String runtime,String model,Backend backend) throws IOException {
        if (backend == null) throw new IllegalArgumentException("Missing backend");
        boolean nnapi = backend == Backend.NNAPI_STRICT;
        if (nnapi && android.os.Build.VERSION.SDK_INT < 29) throw new IOException("NNAPI strict requires Android 10+");
        handle = open(runtime.getBytes(StandardCharsets.UTF_8), model.getBytes(StandardCharsets.UTF_8),nnapi ? 1 : 0);
        if (handle == 0) throw new IOException(nnapi ? "NNAPI 不支持完整模型，请改用 CPU" : "Cannot open local ORT/RallyBall model");
    }
    /** 0 BT.601, 1 BT.709, 2 BT.2020; +4 full range. Missing or vendor tags follow the usual size rule. */
    private static int color(MediaFormat format, int height) {
        int standard=format.containsKey(MediaFormat.KEY_COLOR_STANDARD)?format.getInteger(MediaFormat.KEY_COLOR_STANDARD):0;
        int matrix;
        switch(standard){
            case MediaFormat.COLOR_STANDARD_BT601_NTSC: case MediaFormat.COLOR_STANDARD_BT601_PAL: matrix=0;break;
            case MediaFormat.COLOR_STANDARD_BT709: matrix=1;break;
            case MediaFormat.COLOR_STANDARD_BT2020: matrix=2;break;
            default: matrix=height>=720?1:0;
        }
        boolean full=format.containsKey(MediaFormat.KEY_COLOR_RANGE)&&format.getInteger(MediaFormat.KEY_COLOR_RANGE)==MediaFormat.COLOR_RANGE_FULL;
        return full?matrix+4:matrix;
    }
    private static ByteBuffer samples(Image.Plane plane, boolean wide) {
        ByteBuffer data=plane.getBuffer().slice();
        if(wide)data.position(1); // P010 is little endian with the 10 bits on top: the second byte is the 8-bit value.
        return data.slice();
    }
    private void push(Image image, double seconds, MediaFormat format) throws IOException {
        boolean wide=image!=null && image.getFormat()==ImageFormat.YCBCR_P010;
        if (image == null || !wide && image.getFormat() != ImageFormat.YUV_420_888) throw new IOException("不支持的解码画面格式"+(image==null?"":" "+image.getFormat()));
        Rect crop=image.getCropRect(); int w=crop.width(), h=crop.height();
        if (w<=0 || h<=0 || w>8192 || h>8192 || w%128!=0 || h%72!=0) throw new IOException("不支持的画面尺寸 "+w+"×"+h+"，请使用横屏 720p、1080p 或 4K");
        Image.Plane[] planes=image.getPlanes();
        ByteBuffer y=samples(planes[0],wide), u=samples(planes[1],wide), v=samples(planes[2],wide);
        int ys=planes[0].getRowStride(), us=planes[1].getRowStride(), vs=planes[2].getRowStride();
        int yp=planes[0].getPixelStride(), up=planes[1].getPixelStride(), vp=planes[2].getPixelStride();
        if (frame(handle,seconds,w,h,crop.left,crop.top,color(format,h),y,ys,yp,u,us,up,v,vs,vp)<0) throw new IOException("Frame or model failure");
    }
    public synchronized byte[] analyze(FileDescriptor source, Progress progress) throws IOException, InterruptedException {
        return analyze(source, (FileDescriptor) null, progress);
    }
    public synchronized byte[] analyze(FileDescriptor source, double[] tableBounds, Progress progress) throws IOException, InterruptedException {
        return analyze(source,null,tableBounds,progress);
    }
    /** Pass a second independent open of the same media to overlap audio with video. */
    public synchronized byte[] analyze(FileDescriptor source,FileDescriptor audioSource, Progress progress) throws IOException, InterruptedException {
        return analyze(source,audioSource,null,progress);
    }
    public synchronized byte[] analyze(FileDescriptor source,FileDescriptor audioSource,double[] tableBounds, Progress progress) throws IOException, InterruptedException {
        if (used || handle == 0) throw new IllegalStateException();
        used = true;
        if (tableBounds != null && tableBounds.length > 0 && tableBounds(handle, tableBounds) != 0)
            throw new IOException("手动球桌范围无效，请重新标记");
        checkCancelled();
        final long stream=audioSession();
        if(stream==0)throw new IOException("Cannot allocate audio session");
        boolean released=false;
        Thread worker=null;
        try {
            java.util.concurrent.FutureTask<Boolean> task=new java.util.concurrent.FutureTask<>(()->{
                try { decode(audioSource==null?source:audioSource,null,stream); return true; }
                catch(IOException | IllegalStateException | IllegalArgumentException ex){
                    android.util.Log.w("RallyCut","Audio unavailable; using visual evidence only",ex);
                    return false;
                }
            });
            worker=new Thread(task,"RallyCut-audio");
            if(audioSource==null||source==audioSource)task.run();
            else worker.start();
            byte[] args=decode(source,progress,0);
            worker.join();
            checkCancelled();
            boolean keep=task.get();
            int status=finishAudio(keep?handle:0,stream);
            released=true;
            if(status!=0)throw new IOException("Audio transfer failed");
            byte[] data=result(handle,0,args);
            checkCancelled();
            if(data==null)throw new IOException("No analysis result");
            return data;
        } catch(java.util.concurrent.ExecutionException ex){
            checkCancelled();
            throw new IOException("Audio worker failed",ex.getCause());
        } finally {
            if(!released){
                boolean interrupted=false;
                if(worker!=null){
                    worker.interrupt();
                    while(worker.isAlive())try{worker.join();}catch(InterruptedException e){interrupted=true;}
                }
                finishAudio(0,stream);
                if(interrupted)Thread.currentThread().interrupt();
            }
        }
    }
    private byte[] decode(FileDescriptor source, Progress progress, long stream) throws IOException, InterruptedException {
        boolean audio=stream!=0;
        checkCancelled();
        long nextProgress = 0;
        MediaExtractor demux=new MediaExtractor(); MediaCodec codec=null;
        try {
            demux.setDataSource(source);
            MediaFormat format=null;
            for(int i=0;i<demux.getTrackCount();i++) {
                MediaFormat candidate=demux.getTrackFormat(i);
                if(candidate.getString(MediaFormat.KEY_MIME).startsWith(audio ? "audio/" : "video/")){format=candidate;demux.selectTrack(i);break;}
            }
            if(audio && format==null)return null;
            if(!audio && (format==null || !format.containsKey(MediaFormat.KEY_DURATION))) throw new IOException("Missing video duration");
            if(format.containsKey(MediaFormat.KEY_ROTATION) && format.getInteger(MediaFormat.KEY_ROTATION)!=0) throw new IOException("暂不支持带旋转的视频（"+format.getInteger(MediaFormat.KEY_ROTATION)+"°），请使用横屏拍摄的视频");
            long duration=audio ? 0 : format.getLong(MediaFormat.KEY_DURATION);
            if(!audio)format.setInteger(MediaFormat.KEY_COLOR_FORMAT, MediaCodecInfo.CodecCapabilities.COLOR_FormatYUV420Flexible);
            codec=MediaCodec.createDecoderByType(format.getString(MediaFormat.KEY_MIME));
            codec.configure(format,null,null,0);codec.start();
            MediaCodec.BufferInfo info=new MediaCodec.BufferInfo();
            boolean eos=false;long origin=Long.MIN_VALUE,last=0;int idle=0;
            while(true){
                checkCancelled();
                if(++idle>3000)throw new IOException("Decoder stalled");
                boolean fed=false;
                if(!eos){int in=codec.dequeueInputBuffer(0);if(in>=0){
                    fed=true;
                    int size=demux.readSampleData(codec.getInputBuffer(in),0);
                    if(size<0){codec.queueInputBuffer(in,0,0,0,MediaCodec.BUFFER_FLAG_END_OF_STREAM);eos=true;}
                    else{codec.queueInputBuffer(in,0,size,demux.getSampleTime(),0);demux.advance();}
                    idle=0;
                }}
                int out=codec.dequeueOutputBuffer(info,fed?0:10000);
                if(out<0)continue;
                idle=0;
                try {
                    if(info.size>0 && (info.flags&MediaCodec.BUFFER_FLAG_CODEC_CONFIG)==0){
                        if(audio){
                            MediaFormat fmt=codec.getOutputFormat(out);
                            if(fmt.containsKey(MediaFormat.KEY_PCM_ENCODING) && fmt.getInteger(MediaFormat.KEY_PCM_ENCODING)!=android.media.AudioFormat.ENCODING_PCM_16BIT)
                                throw new IOException("Expected PCM16");
                            ByteBuffer bytes=codec.getOutputBuffer(out);
                            if(bytes==null || pcm(stream,info.presentationTimeUs/1e6,fmt.getInteger(MediaFormat.KEY_SAMPLE_RATE),
                                    fmt.getInteger(MediaFormat.KEY_CHANNEL_COUNT),bytes.slice())!=0) throw new IOException("Audio conversion failed");
                        }else{
                        if(origin==Long.MIN_VALUE)origin=info.presentationTimeUs;
                        last=info.presentationTimeUs-origin;
                        MediaFormat fmt=codec.getOutputFormat(out);
                        try(Image image=codec.getOutputImage(out)){push(image,last/1e6,fmt);}
                        if (progress != null && last >= nextProgress) {
                            progress.onFrame(last, duration);
                            nextProgress = last + 250000;
                        }
                        }
                    }
                } finally {codec.releaseOutputBuffer(out,false);}
                if((info.flags&MediaCodec.BUFFER_FLAG_END_OF_STREAM)!=0)break;
            }
            if(audio)return null;
            if(origin==Long.MIN_VALUE||last<duration-Math.max(1000000,duration/500))throw new IOException("Incomplete decode");
            return ("{\"duration\":"+duration/1e6+",\"video_origin\":"+origin/1e6+"}").getBytes(StandardCharsets.UTF_8);
        } finally {
            try { if(codec!=null)codec.release(); } finally { demux.release(); }
        }
    }
    private long nextPreview;
    /** Call from the worker's progress callback. Null means refresh is throttled. */
    public synchronized byte[] preview() {
        long now = android.os.SystemClock.elapsedRealtime();
        if (handle == 0 || cancelled || now < nextPreview) return null;
        byte[] snapshot = result(handle,2,new byte[]{123,125});
        long end = android.os.SystemClock.elapsedRealtime();
        nextPreview = end + Math.max(500L, (end-now)*30L);
        return snapshot;
    }
    private static native byte[] editPlan(byte[] json);
    public static byte[] plan(byte[] json) throws IOException {
        byte[] data=editPlan(json);
        if(data==null)throw new IOException("Invalid edit plan");
        return data;
    }
    @Override public synchronized void close(){if(handle!=0){closeNative(handle);handle=0;}}
}

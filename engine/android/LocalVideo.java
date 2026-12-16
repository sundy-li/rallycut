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
    private static native long open(byte[] runtime, byte[] model);
    private static native int frame(long handle, double pts, int w, int h, ByteBuffer pixels, int stride);
    private static native byte[] result(long handle, int operation, byte[] request);
    private static native void closeNative(long handle);
    private long handle;
    private boolean used;
    private volatile boolean cancelled;
    public interface Progress { void onFrame(long ptsUs, long durationUs); }
    public void cancel() { cancelled = true; }
    private void checkCancelled() throws InterruptedException {
        if (cancelled || Thread.currentThread().isInterrupted()) throw new InterruptedException("Analysis cancelled");
    }
    private ByteBuffer bgra;
    public LocalVideo(String runtime, String model) throws IOException {
        handle = open(runtime.getBytes(StandardCharsets.UTF_8), model.getBytes(StandardCharsets.UTF_8));
        if (handle == 0) throw new IOException("Cannot open local ORT/BlurBall model");
    }
    private static int clip(int x) { return Math.min(255, Math.max(0, x)); }
    private void push(Image image, double seconds, boolean hd) throws IOException {
        if (image == null || image.getFormat() != ImageFormat.YUV_420_888) throw new IOException("Expected YUV420");
        Rect crop=image.getCropRect(); int w=crop.width(), h=crop.height();
        if (w<=0 || h<=0 || w>8192 || h>8192 || w%128!=0 || h%72!=0) throw new IOException("Unsupported frame size");
        if (bgra==null) bgra=ByteBuffer.allocateDirect(w*h*4);
        if (bgra.capacity()!=w*h*4) throw new IOException("Resolution changed");
        bgra.clear();
        Image.Plane[] planes=image.getPlanes();
        ByteBuffer y=planes[0].getBuffer().slice(), u=planes[1].getBuffer().slice(), v=planes[2].getBuffer().slice();
        int ys=planes[0].getRowStride(), us=planes[1].getRowStride(), vs=planes[2].getRowStride();
        int yp=planes[0].getPixelStride(), up=planes[1].getPixelStride(), vp=planes[2].getPixelStride();
        for (int row=crop.top;row<crop.bottom;row++) for (int col=crop.left;col<crop.right;col++) {
            int l=298*((y.get(row*ys+col*yp)&255)-16);
            int cb=(u.get((row/2)*us+(col/2)*up)&255)-128;
            int cr=(v.get((row/2)*vs+(col/2)*vp)&255)-128;
            bgra.put((byte)clip((l+(hd?541:516)*cb+128)>>8));
            bgra.put((byte)clip((l-(hd?55:100)*cb-(hd?136:208)*cr+128)>>8));
            bgra.put((byte)clip((l+(hd?459:409)*cr+128)>>8)).put((byte)255);
        }
        if (frame(handle,seconds,w,h,bgra,4*w)<0) throw new IOException("Frame or model failure");
    }
    public synchronized byte[] analyze(FileDescriptor source, Progress progress) throws IOException, InterruptedException {
        if (used || handle==0) throw new IllegalStateException();
        used=true;
        checkCancelled();
        long nextProgress = 0;
        MediaExtractor demux=new MediaExtractor(); MediaCodec codec=null;
        try {
            demux.setDataSource(source);
            MediaFormat format=null;
            for(int i=0;i<demux.getTrackCount();i++) {
                MediaFormat candidate=demux.getTrackFormat(i);
                if(candidate.getString(MediaFormat.KEY_MIME).startsWith("video/")){format=candidate;demux.selectTrack(i);break;}
            }
            if(format==null || !format.containsKey(MediaFormat.KEY_DURATION)) throw new IOException("Missing video duration");
            if(format.containsKey(MediaFormat.KEY_ROTATION) && format.getInteger(MediaFormat.KEY_ROTATION)!=0) throw new IOException("Rotation unsupported");
            long duration=format.getLong(MediaFormat.KEY_DURATION);
            format.setInteger(MediaFormat.KEY_COLOR_FORMAT, MediaCodecInfo.CodecCapabilities.COLOR_FormatYUV420Flexible);
            codec=MediaCodec.createDecoderByType(format.getString(MediaFormat.KEY_MIME));
            codec.configure(format,null,null,0);codec.start();
            MediaCodec.BufferInfo info=new MediaCodec.BufferInfo();
            boolean eos=false;long origin=Long.MIN_VALUE,last=0;int idle=0;
            while(true){
                checkCancelled();
                if(++idle>3000)throw new IOException("Decoder stalled");
                if(!eos){int in=codec.dequeueInputBuffer(10000);if(in>=0){
                    int size=demux.readSampleData(codec.getInputBuffer(in),0);
                    if(size<0){codec.queueInputBuffer(in,0,0,0,MediaCodec.BUFFER_FLAG_END_OF_STREAM);eos=true;}
                    else{codec.queueInputBuffer(in,0,size,demux.getSampleTime(),0);demux.advance();}
                    idle=0;
                }}
                int out=codec.dequeueOutputBuffer(info,10000);
                if(out<0)continue;
                idle=0;
                try {
                    if(info.size>0 && (info.flags&MediaCodec.BUFFER_FLAG_CODEC_CONFIG)==0){
                        if(origin==Long.MIN_VALUE)origin=info.presentationTimeUs;
                        last=info.presentationTimeUs-origin;
                        MediaFormat fmt=codec.getOutputFormat(out);
                        if(fmt.containsKey(MediaFormat.KEY_COLOR_RANGE)&&fmt.getInteger(MediaFormat.KEY_COLOR_RANGE)!=MediaFormat.COLOR_RANGE_LIMITED)throw new IOException("Expected limited range");
                        int color=fmt.containsKey(MediaFormat.KEY_COLOR_STANDARD)?fmt.getInteger(MediaFormat.KEY_COLOR_STANDARD):MediaFormat.COLOR_STANDARD_BT709;
                        if(color!=MediaFormat.COLOR_STANDARD_BT709 && color!=MediaFormat.COLOR_STANDARD_BT601_NTSC && color!=MediaFormat.COLOR_STANDARD_BT601_PAL)throw new IOException("Unsupported color standard");
                        try(Image image=codec.getOutputImage(out)){push(image,last/1e6,color==MediaFormat.COLOR_STANDARD_BT709);}
                        if (progress != null && last >= nextProgress) {
                            progress.onFrame(last, duration);
                            nextProgress = last + 250000;
                        }
                    }
                } finally {codec.releaseOutputBuffer(out,false);}
                if((info.flags&MediaCodec.BUFFER_FLAG_END_OF_STREAM)!=0)break;
            }
            if(origin==Long.MIN_VALUE||last<duration-Math.max(1000000,duration/500))throw new IOException("Incomplete decode");
            byte[] data=result(handle,0,("{\"duration\":"+duration/1e6+"}").getBytes(StandardCharsets.UTF_8));
            checkCancelled();
            if(data==null)throw new IOException("No analysis result");
            return data;
        } finally {if(codec!=null)codec.release();demux.release();bgra=null;}
    }
    public synchronized byte[] plan(byte[] json) throws IOException {
        if (handle == 0) throw new IllegalStateException("Session closed");
        byte[] data=result(handle,1,json);
        if(data==null)throw new IOException("Invalid edit plan");
        return data;
    }
    @Override public synchronized void close(){if(handle!=0){closeNative(handle);handle=0;}}
}

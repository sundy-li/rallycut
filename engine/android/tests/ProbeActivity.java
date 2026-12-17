package org.rallycut.probe;
import android.app.Activity;
import android.os.Bundle;
import android.widget.TextView;
import android.view.WindowManager;
import org.rallycut.engine.LocalVideo;
import java.io.*;
import java.nio.charset.StandardCharsets;
import java.security.MessageDigest;
import org.json.JSONObject;

public final class ProbeActivity extends Activity {
    private TextView label;
    private volatile LocalVideo active;
    private volatile boolean stopped;
    private void show(String s){
        android.util.Log.i("RallyBench",s);
        runOnUiThread(()->label.setText("RallyCut · Vulkan FP16\n\n"+s));
    }
    public void onCreate(Bundle state){
        super.onCreate(state);
        getWindow().addFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON);
        label=new TextView(this);label.setTextSize(21);label.setGravity(17);setContentView(label);
        new Thread(()->{
            try {
                File root=getExternalFilesDir(null);
                String model=new File(root,"model.onnx").getAbsolutePath();
                String ort=getApplicationInfo().nativeLibraryDir+"/libonnxruntime.so";
                android.net.Uri clip=getIntent().getData();
                int rounds=clip==null?3:1;
                if(clip==null)clip=android.net.Uri.fromFile(new File(root,"sample.mp4"));
                else if(!"media".equals(clip.getAuthority())||!"content".equals(clip.getScheme()))throw new IOException("media URI required");
                show("准备本机测试片…");
                if(LocalVideo.verifyModel(ort,model)!=0)throw new IOException("model check");
                for(int i=1;i<=rounds&&!stopped;i++){
                    int run=i;
                    long opened=System.nanoTime();
                    try(LocalVideo video=new LocalVideo(ort,model); android.os.ParcelFileDescriptor in=getContentResolver().openFileDescriptor(clip,"r");
                        android.os.ParcelFileDescriptor audio=getContentResolver().openFileDescriptor(clip,"r")){

                        active=video;
                        if(stopped)return;
                        long start=System.nanoTime();
                        byte[] bytes=video.analyze(in.getFileDescriptor(),audio.getFileDescriptor(),(pts,total)->{
                            video.preview();
                            runOnUiThread(()->label.setText("RallyCut · Vulkan FP16\n第 "+run+" / "+rounds+" 轮 · "+pts*100/total+"%"));
                        });
                        double seconds=(System.nanoTime()-start)/1e9;
                        JSONObject doc=new JSONObject(new String(bytes,StandardCharsets.UTF_8));
                        int frames=doc.getInt("sampled_frames");
                        String hash=new java.math.BigInteger(1,MessageDigest.getInstance("SHA-256").digest(bytes)).toString(16);
                        org.json.JSONArray rallies=doc.getJSONArray("rallies");
                        android.util.Log.i("RallyBench","detections="+doc.getInt("detection_frames")+" tracks="+doc.getJSONArray("tracks").length()+" rallies="+rallies.length());
                        show("run="+run+" frames="+frames+" seconds="+seconds+" fps="+frames/seconds+" init="+(start-opened)/1e9+" hash="+hash);
                    }finally{active=null;}
                }
            }catch(Throwable t){show("ERROR "+t);}
            finally{runOnUiThread(()->getWindow().clearFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON));}
        }).start();
    }
    public void onDestroy(){stopped=true;LocalVideo v=active;if(v!=null)v.cancel();super.onDestroy();}
}

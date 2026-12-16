package org.rallycut.trial;

import android.app.Activity;
import android.content.Intent;
import android.graphics.drawable.GradientDrawable;
import android.net.Uri;
import android.os.Bundle;
import android.os.ParcelFileDescriptor;
import android.view.View;
import android.view.WindowManager;
import android.widget.*;
import java.io.*;
import java.nio.charset.StandardCharsets;
import android.app.AlertDialog;
import java.util.*;
import java.util.concurrent.*;
import org.json.*;
import org.rallycut.engine.LocalVideo;

public final class MainActivity extends Activity {
    private static final int MODEL=1, VIDEO=2, MINT=0xff75efbf, BG=0xff101817;
    private final ExecutorService jobs=Executors.newSingleThreadExecutor();
    private volatile boolean cancelled;
    private volatile LocalVideo active;
    private File model;
    private Button choose, cancel, download;
    private boolean ready;
    private String runtime(){return getApplicationInfo().nativeLibraryDir+"/libonnxruntime.so";}
    private ProgressBar progress;
    private TextView status, summary;
    private ListView list;
    private VideoView player;
    private ImageView trace;
    private void preview(byte[] bytes) {
        try {
            JSONObject live=new JSONObject(new String(bytes,StandardCharsets.UTF_8));
            android.graphics.Bitmap bitmap=android.graphics.Bitmap.createBitmap(640,360,android.graphics.Bitmap.Config.ARGB_8888);
            android.graphics.Canvas canvas=new android.graphics.Canvas(bitmap);
            canvas.drawColor(0xff172825);
            android.graphics.Paint paint=new android.graphics.Paint(android.graphics.Paint.ANTI_ALIAS_FLAG);
            paint.setColor(MINT);paint.setStrokeWidth(3);
            JSONArray tracks=live.getJSONArray("tracks");
            for(int i=0;i<tracks.length();i++) {
                JSONArray points=tracks.getJSONObject(i).getJSONArray("points");
                float x=0,y=0;
                for(int j=0;j<points.length();j++) {
                    JSONObject p=points.getJSONObject(j);
                    float nx=(float)p.getDouble("x")*640,ny=(float)p.getDouble("y")*360;
                    if(j>0)canvas.drawLine(x,y,nx,ny,paint);
                    x=nx;y=ny;
                }
                if(points.length()>0)canvas.drawCircle(x,y,5,paint);
            }
            String label="近期轨迹  ·  候选回合 "+live.getInt("rally_count")+"  ·  最终以分析结果为准";
            ArrayList<String> rows=new ArrayList<>();
            JSONArray rallies=live.getJSONArray("rallies");
            for(int i=rallies.length()-1;i>=0;i--){
                JSONObject r=rallies.getJSONObject(i);
                rows.add(clock(r.getDouble("start"))+" — "+clock(r.getDouble("end")));
            }
            runOnUiThread(()->{
                if(cancelled||isDestroyed())return;
                trace.setVisibility(View.VISIBLE);trace.setImageBitmap(bitmap);summary.setText(label);
                list.setAdapter(new ArrayAdapter<>(this,android.R.layout.simple_list_item_1,rows));
            });
        } catch(JSONException e){android.util.Log.w("RallyCut","Invalid preview",e);}
    }
    private int stopAt=-1;
    private final Runnable stopClip=new Runnable(){
        public void run(){
            if(stopAt<0)return;
            if(player.getCurrentPosition()>=stopAt){player.pause();stopAt=-1;}
            else player.postDelayed(this,60);
        }
    };
    private int dp(int v){return Math.round(v*getResources().getDisplayMetrics().density);}
    private TextView text(LinearLayout root,String label,int size,int color){
        TextView v=new TextView(this);v.setText(label);v.setTextSize(size);v.setTextColor(color);
        v.setPadding(0,dp(6),0,dp(6));root.addView(v,-1,-2);return v;
    }
    private Button button(LinearLayout root,String label,int color){
        Button v=new Button(this);v.setText(label);v.setTextColor(BG);v.setTextSize(16);
        GradientDrawable shape=new GradientDrawable();shape.setColor(color);shape.setCornerRadius(dp(12));v.setBackground(shape);
        root.addView(v,-1,dp(50));return v;
    }
    @Override public void onCreate(Bundle state){
        super.onCreate(state);model=new File(getFilesDir(),"BlurBall.onnx");
        getWindow().setStatusBarColor(BG);getWindow().setNavigationBarColor(BG);
        LinearLayout root=new LinearLayout(this);root.setOrientation(LinearLayout.VERTICAL);root.setBackgroundColor(BG);
        root.setPadding(dp(20),dp(12),dp(20),dp(8));setContentView(root);
        text(root,"RallyCut   /   Android 试用版",21,MINT);
        text(root,"本机分析  ·  视频不上传  ·  支持音频辅助",13,0xffacc2bb);
        trace=new ImageView(this);root.addView(trace,-1,dp(160));trace.setVisibility(View.GONE);
        player=new VideoView(this);root.addView(player,-1,dp(178));player.setVisibility(View.GONE);
        player.setOnClickListener(v->{if(player.isPlaying())player.pause();else player.start();});
        player.setOnErrorListener((mp,a,b)->{status.setText("此视频无法回放，请尝试 H.264 MP4");return true;});
        status=text(root,"正在检查本机模型…",16,0xfff3f7f6);
        progress=new ProgressBar(this,null,android.R.attr.progressBarStyleHorizontal);progress.setMax(1000);root.addView(progress,-1,dp(22));
        download=button(root,ModelSource.URL.isEmpty()?"从 HTTPS 链接下载模型":"下载模型 · 5.1 MiB",MINT);
        download.setOnClickListener(v->promptDownload());
        choose=button(root,"",0xffb5d5ca);cancel=button(root,"取消",0xffffbc96);
        choose.setOnClickListener(v->{startActivityForResult(new Intent(Intent.ACTION_OPEN_DOCUMENT).addCategory(Intent.CATEGORY_OPENABLE).setType(ready?"video/*":"*/*"),ready?VIDEO:MODEL);});
        cancel.setOnClickListener(v->{cancelled=true;LocalVideo session=active;if(session!=null)session.cancel();status.setText("正在取消…");});
        summary=text(root,"",15,MINT);list=new ListView(this);root.addView(list,new LinearLayout.LayoutParams(-1,0,1));busy(true);cancel.setVisibility(View.GONE);
        jobs.execute(()->{
            try {
                int code=model.isFile()?LocalVideo.verifyModel(runtime(),model.getAbsolutePath()):-1;
                if(code==-1 && ModelSource.EMBEDDED){
                    install(null,null,false);
                    return;
                }
                runOnUiThread(()->{ready=code==0;status.setText(ready?"请选择横屏 720p 或 1080p 短片。":code==-2?"模型前向自检失败":"请选择配套的 BlurBall.onnx，或使用你有权访问的 HTTPS 直链。");});
            } catch(Exception | LinkageError error) {
                runOnUiThread(()->status.setText("模型准备失败，请检查剩余空间或重新导入模型。"));
            } finally { runOnUiThread(()->busy(false)); }
        });
    }
    private void busy(boolean running){
        download.setVisibility(!ModelSource.EMBEDDED&&!running&&!ready?View.VISIBLE:View.GONE);
        choose.setText(ready?"选择视频并分析":"导入本地模型");choose.setVisibility(running?View.GONE:View.VISIBLE);
        cancel.setVisibility(running?View.VISIBLE:View.GONE);
        if(running)getWindow().addFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON);
        else getWindow().clearFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON);
    }
    private void promptDownload(){
        EditText input=new EditText(this);input.setSingleLine();input.setHint("https://…/BlurBall.onnx");
        input.setText(ModelSource.URL);
        CheckBox mirror=new CheckBox(this);
        mirror.setText("公开模型优先使用 hf-mirror.com，失败后回到 Hugging Face");
        mirror.setChecked(!ModelSource.URL.isEmpty());
        LinearLayout options=new LinearLayout(this);options.setOrientation(LinearLayout.VERTICAL);
        options.addView(input);options.addView(mirror);
        new AlertDialog.Builder(this).setTitle("下载模型 · 5.1 MiB").setMessage("镜像会收到模型路径，仅用于公开的固定版本链接。自定义地址请取消勾选。视频不会上传。")
            .setView(options).setNegativeButton("取消",null).setPositiveButton("开始下载",(d,i)->{
                try{java.net.URL url=ModelStore.checked(input.getText().toString().trim());
                    boolean useMirror=mirror.isChecked();
                    ModelStore.sources(url,useMirror);
                    cancelled=false;busy(true);progress.setProgress(0);jobs.execute(()->{
                        try{install(null,url,useMirror);}catch(Exception e){runOnUiThread(()->status.setText(cancelled?"已取消，可重新输入链接续传":"下载未完成："+e.getMessage()));}
                        finally{runOnUiThread(()->busy(false));}
                    });
                }catch(IOException e){status.setText(mirror.isChecked()?"请使用带 40 位提交 ID 的公开 Hugging Face 直链，或关闭镜像":"请输入有效的 HTTPS 模型直链");}
            }).show();
    }
    private void install(Uri uri,java.net.URL url,boolean mirror)throws Exception{
        synchronized(ModelStore.class){
            if(cancelled)throw new InterruptedException();
            installExclusive(uri,url,mirror);
        }
    }
    private void installExclusive(Uri uri,java.net.URL url,boolean mirror)throws Exception{
        File part=new File(getFilesDir(),url==null?"import.part":"onnx-ed84f906.part");
        ModelStore.Listener listener=bytes->{
            if(cancelled||Thread.currentThread().isInterrupted())throw new InterruptedException();
            runOnUiThread(()->{progress.setProgress((int)Math.min(990,bytes*1000L/ModelStore.SIZE));
                status.setText(bytes==ModelStore.SIZE?"正在校验模型并测试推理…":(url==null?"导入":"下载")+"  "+bytes/1024+" / "+ModelStore.SIZE/1024+" KiB");});
        };
        try{
            if(url!=null)new ModelStore().download(url,mirror,part,listener);
            else try(InputStream in=uri==null?getAssets().open("models/BlurBall.onnx"):getContentResolver().openInputStream(uri)){
                if(in==null)throw new IOException("无法读取模型文件");
                ModelStore.copy(in,part,0,listener);
            }
            ModelStore.publish(part,model,runtime(),listener);
            runOnUiThread(()->{ready=true;progress.setProgress(1000);status.setText("模型已就绪。请选择横屏 720p 或 1080p 短片。");});
        }finally{if(url==null)part.delete();}
    }
    @Override protected void onActivityResult(int request,int result,Intent intent){
        super.onActivityResult(request,result,intent);if(result!=RESULT_OK||intent==null||intent.getData()==null)return;
        Uri uri=intent.getData();cancelled=false;busy(true);stopAt=-1;player.removeCallbacks(stopClip);player.stopPlayback();player.setVisibility(View.GONE);
        list.setOnItemClickListener(null);list.setAdapter(null);summary.setText("");progress.setProgress(0);status.setText(request==MODEL?"正在校验模型…":"正在准备模型和音频…");
        jobs.execute(()->{
            try{
                if(request==MODEL){install(uri,null,false);return;}
                try(ParcelFileDescriptor file=getContentResolver().openFileDescriptor(uri,"r");
                    LocalVideo session=new LocalVideo(runtime(),model.getAbsolutePath())){
                    active=session;if(cancelled)throw new InterruptedException();
                    byte[] data=session.analyze(file.getFileDescriptor(),(pts,duration)->{
                        byte[] snapshot=session.preview();
                        if(snapshot!=null)preview(snapshot);
                        runOnUiThread(()->{
                        if(cancelled)return;int value=(int)Math.min(999,pts*1000.0/Math.max(1,duration));progress.setProgress(value);status.setText("分析中  "+value/10+"%   ·   "+clock(pts/1e6)+" / "+clock(duration/1e6));});});
                    JSONObject doc=new JSONObject(new String(data,StandardCharsets.UTF_8));JSONArray rallies=doc.getJSONArray("rallies");
                    int[] starts=new int[rallies.length()],ends=new int[rallies.length()];List<String> labels=new ArrayList<>();
                    for(int i=0;i<starts.length;i++){JSONObject r=rallies.getJSONObject(i);double a=r.getDouble("start"),b=r.getDouble("end");starts[i]=(int)(1000*a);ends[i]=(int)(1000*b);labels.add(String.format(Locale.ROOT,"%02d     %s — %s       %.1f 秒",i+1,clock(a),clock(b),b-a));}
                    runOnUiThread(()->{
                        if(isDestroyed()||cancelled)return;progress.setProgress(1000);status.setText("分析完成  ·  "+doc.optInt("sampled_frames")+" 帧  ·  "+(doc.has("audio_impacts")?"音频辅助":"仅视觉"));
                        summary.setText(labels.isEmpty()?"没有识别到回合":"识别到 "+labels.size()+" 个回合，点选回看");
                        player.setVisibility(View.VISIBLE);player.setVideoURI(uri);player.setOnPreparedListener(mp->player.seekTo(1));
                        list.setAdapter(new ArrayAdapter<>(this,android.R.layout.simple_list_item_1,labels));
                        list.setOnItemClickListener((p,v,i,id)->{player.removeCallbacks(stopClip);stopAt=ends[i];player.seekTo(starts[i]);player.start();player.post(stopClip);});
                    });
                }
            }catch(Exception|LinkageError e){runOnUiThread(()->status.setText("处理失败："+e.getMessage()));}
            finally{active=null;runOnUiThread(()->{trace.setImageDrawable(null);trace.setVisibility(View.GONE);if(cancelled)status.setText("已取消");if(player.getVisibility()!=View.VISIBLE){summary.setText("");list.setAdapter(null);}busy(false);});}
        });
    }
    private static String clock(double sec){return String.format(Locale.ROOT,"%02d:%02d",(int)sec/60,(int)sec%60);}
    @Override public void onDestroy(){cancelled=true;jobs.shutdownNow();player.removeCallbacks(stopClip);player.stopPlayback();super.onDestroy();}
}

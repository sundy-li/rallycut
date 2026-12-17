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
    private Button choose, cancel, download, save;
    private byte[] pendingPlan;
    private MovieExport movie;
    private void exportMovie(Uri source,JSONArray segments)throws IOException{
        movie=new MovieExport(this,jobs,new MovieExport.Callback(){
            public void progress(int percent){progress.setProgress(percent*10);status.setText("正在导出 MP4 · "+percent+"%");}
            public void done(String message){
                movie=null;if(isDestroyed())return;
                busy(false);save.setVisibility(View.VISIBLE);list.setEnabled(true);updateSelection();
                status.setText(message);progress.setProgress(message.startsWith("已保存")?1000:0);
            }
        });
        player.removeCallbacks(stopClip);player.pause();busy(true);list.setEnabled(false);
        save.setVisibility(View.GONE);progress.setProgress(0);status.setText("正在准备导出…");
        movie.start(source,segments);
    }
    private static final int SAVE_PLAN=3;
    private void updateSelection(){
        int count=list.getCheckedItemCount();
        save.setText("导出  ·  已选 "+count+" / "+list.getCount());
        save.setEnabled(count>0);
    }
    private void planDialog(Uri source,JSONArray rallies,double duration){
        LinearLayout fields=new LinearLayout(this);fields.setOrientation(LinearLayout.VERTICAL);
        EditText[] values={new EditText(this),new EditText(this)};
        String[] names={"发球前保留（秒）","结束后保留（秒）"};
        for(int i=0;i<2;i++){
            text(fields,names[i],14,MINT);
            values[i].setInputType(android.text.InputType.TYPE_CLASS_NUMBER|android.text.InputType.TYPE_NUMBER_FLAG_DECIMAL);
            values[i].setText("0.5");fields.addView(values[i]);
        }
        boolean gallery=android.os.Build.VERSION.SDK_INT>=29;
        CheckBox json=new CheckBox(this);json.setText("仅保存 JSON 剪辑计划");json.setChecked(!gallery);json.setEnabled(gallery);fields.addView(json);
        new AlertDialog.Builder(this).setTitle("导出所选回合").setMessage(gallery?"MP4 将保存到相册 Movies/RallyCut。":"相册导出需要 Android 10 或以上。")
            .setView(fields).setNegativeButton("取消",null).setPositiveButton("继续",(dialog,which)->{
                try {
                    double pre=Double.parseDouble(values[0].getText().toString());
                    double post=Double.parseDouble(values[1].getText().toString());
                    if(!(pre>=0&&pre<=60&&post>=0&&post<=60))throw new NumberFormatException();
                    for(int i=0;i<rallies.length();i++)rallies.getJSONObject(i).put("selected",list.isItemChecked(i));
                    JSONObject request=new JSONObject().put("duration",duration).put("pre_roll",pre).put("post_roll",post).put("rallies",rallies);
                    byte[] segments=LocalVideo.plan(request.toString().getBytes(StandardCharsets.UTF_8));
                    JSONArray clips=new JSONArray(new String(segments,StandardCharsets.UTF_8));
                    if(gallery&&!json.isChecked()){exportMovie(source,clips);return;}
                    request.put("segments",clips);
                    pendingPlan=request.toString(2).getBytes(StandardCharsets.UTF_8);
                    startActivityForResult(new Intent(Intent.ACTION_CREATE_DOCUMENT).addCategory(Intent.CATEGORY_OPENABLE)
                        .setType("application/json").putExtra(Intent.EXTRA_TITLE,"RallyCut-plan.json"),SAVE_PLAN);
                } catch(NumberFormatException e){status.setText("请填写 0 至 60 秒之间的数字");}
                catch(Exception e){pendingPlan=null;status.setText("无法生成计划："+e.getMessage());}
            }).show();
    }
    private void stageGpuPart(String suffix,int length,String expected)throws Exception{
        File source=new File(getExternalFilesDir(null),"BlurBall.onnx"+suffix);
        File target=new File(getFilesDir(),source.getName());
        if(source.length()!=length)throw new IOException("缺少配套 GPU 模型");
        byte[] data=new byte[length];
        try(DataInputStream in=new DataInputStream(new FileInputStream(source))){in.readFully(data);}
        byte[] digest=java.security.MessageDigest.getInstance("SHA-256").digest(data);
        if(!String.format(Locale.ROOT,"%064x",new java.math.BigInteger(1,digest)).equals(expected))throw new IOException("GPU 模型校验失败");
        try(FileOutputStream out=new FileOutputStream(target)){out.write(data);}
    }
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
        text(root,ModelSource.VULKAN?"RallyCut   /   GPU 实验版":"RallyCut   /   Android 试用版",21,MINT);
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
        cancel.setOnClickListener(v->{if(movie!=null){movie.cancel();return;}cancelled=true;LocalVideo session=active;if(session!=null)session.cancel();status.setText("正在取消…");});
        save=button(root,"",MINT);save.setVisibility(View.GONE);
        summary=text(root,"",15,MINT);list=new ListView(this);root.addView(list,new LinearLayout.LayoutParams(-1,0,1));busy(true);cancel.setVisibility(View.GONE);
        jobs.execute(()->{
            try {
                if(ModelSource.VULKAN){
                    stageGpuPart(".param",20554,"56428a40d3c28aac29ff92d37859e9f8700b7072cbeaf37d82d7756ba9f5844c");
                    stageGpuPart(".bin",5171016,"cad5abca7890d312216d4a101178e2a95dfdc57141f87d7827fc85f05746b560");
                    try(LocalVideo check=new LocalVideo(runtime(),model.getAbsolutePath())){
                        runOnUiThread(()->{ready=true;status.setText("Vulkan FP16 · 请选择横屏视频，识别结果可能与 CPU 不同");});
                    }
                    return;
                }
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
        choose.setEnabled(!ModelSource.VULKAN||ready);
        download.setVisibility(!ModelSource.VULKAN&&!ModelSource.EMBEDDED&&!running&&!ready?View.VISIBLE:View.GONE);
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
        super.onActivityResult(request,result,intent);
        if(request==SAVE_PLAN){
            byte[] bytes=pendingPlan;pendingPlan=null;
            if(result!=RESULT_OK||intent==null||intent.getData()==null)return;
            if(bytes==null){status.setText("请重新选择回合生成计划");return;}
            Uri target=intent.getData();save.setEnabled(false);choose.setEnabled(false);
            jobs.execute(()->{
                try {
                    try(OutputStream out=getContentResolver().openOutputStream(target,"wt")){
                        if(out==null)throw new IOException("无法写入");out.write(bytes);
                    }
                    runOnUiThread(()->status.setText("剪辑计划已保存 · JSON"));
                }catch(Exception e){runOnUiThread(()->status.setText("保存失败："+e.getMessage()));}
                finally{runOnUiThread(()->{choose.setEnabled(true);updateSelection();});}
            });return;
        }
        if(result!=RESULT_OK||intent==null||intent.getData()==null)return;
        save.setVisibility(View.GONE);save.setOnClickListener(null);list.clearChoices();list.setChoiceMode(ListView.CHOICE_MODE_NONE);list.setOnItemLongClickListener(null);
        Uri uri=intent.getData();cancelled=false;busy(true);stopAt=-1;player.removeCallbacks(stopClip);player.stopPlayback();player.setVisibility(View.GONE);
        list.setOnItemClickListener(null);list.setAdapter(null);summary.setText("");progress.setProgress(0);status.setText(request==MODEL?"正在校验模型…":"正在准备模型和音频…");
        jobs.execute(()->{
            try{
                if(request==MODEL){install(uri,null,false);return;}
                try(ParcelFileDescriptor file=getContentResolver().openFileDescriptor(uri,"r");
                    LocalVideo session=new LocalVideo(runtime(),model.getAbsolutePath())){
                    active=session;if(cancelled)throw new InterruptedException();
                    long[] durationUs={0};
                    byte[] data=session.analyze(file.getFileDescriptor(),(pts,duration)->{
                        durationUs[0]=duration;
                        byte[] snapshot=session.preview();
                        if(snapshot!=null)preview(snapshot);
                        runOnUiThread(()->{
                        if(cancelled)return;int value=(int)Math.min(999,pts*1000.0/Math.max(1,duration));progress.setProgress(value);status.setText("分析中  "+value/10+"%   ·   "+clock(pts/1e6)+" / "+clock(duration/1e6));});});
                    JSONObject doc=new JSONObject(new String(data,StandardCharsets.UTF_8));JSONArray rallies=doc.getJSONArray("rallies");
                    int[] starts=new int[rallies.length()],ends=new int[rallies.length()];List<String> labels=new ArrayList<>();
                    for(int i=0;i<starts.length;i++){JSONObject r=rallies.getJSONObject(i);double a=r.getDouble("start"),b=r.getDouble("end");starts[i]=(int)(1000*a);ends[i]=(int)(1000*b);labels.add(String.format(Locale.ROOT,"%02d     %s — %s       %.1f 秒",i+1,clock(a),clock(b),b-a));}
                    runOnUiThread(()->{
                        if(isDestroyed()||cancelled)return;progress.setProgress(1000);status.setText("分析完成  ·  "+doc.optInt("sampled_frames")+" 帧  ·  "+(doc.has("audio_impacts")?"音频辅助":"仅视觉"));
                        summary.setText(labels.isEmpty()?"没有识别到回合":"点击勾选或取消，长按回看");
                        player.setVisibility(View.VISIBLE);player.setVideoURI(uri);player.setOnPreparedListener(mp->player.seekTo(1));
                        list.setChoiceMode(ListView.CHOICE_MODE_MULTIPLE);
                        list.setAdapter(new ArrayAdapter<>(this,android.R.layout.simple_list_item_multiple_choice,labels));
                        for(int i=0;i<labels.size();i++)list.setItemChecked(i,true);
                        list.setOnItemClickListener((p,v,i,id)->updateSelection());
                        list.setOnItemLongClickListener((p,v,i,id)->{player.removeCallbacks(stopClip);stopAt=ends[i];player.seekTo(starts[i]);player.start();player.postDelayed(stopClip,150);return true;});
                        if(!labels.isEmpty()){
                            save.setVisibility(View.VISIBLE);updateSelection();
                            save.setOnClickListener(v->planDialog(uri,rallies,durationUs[0]/1e6));
                        }
                    });
                }
            }catch(Exception|LinkageError e){runOnUiThread(()->status.setText("处理失败："+e.getMessage()));}
            finally{active=null;runOnUiThread(()->{trace.setImageDrawable(null);trace.setVisibility(View.GONE);if(cancelled)status.setText("已取消");if(player.getVisibility()!=View.VISIBLE){summary.setText("");list.setAdapter(null);}busy(false);});}
        });
    }
    private static String clock(double sec){return String.format(Locale.ROOT,"%02d:%02d",(int)sec/60,(int)sec%60);}
    @Override public void onDestroy(){cancelled=true;if(movie!=null){movie.cancel();jobs.shutdown();}else jobs.shutdownNow();player.removeCallbacks(stopClip);player.stopPlayback();super.onDestroy();}
}

package org.rallycut.trial;

import android.app.Instrumentation;
import android.net.Uri;
import android.os.Bundle;
import java.io.*;
import java.util.concurrent.*;
import org.json.JSONArray;
import org.rallycut.engine.LocalVideo;

public class ExportSmoke extends Instrumentation {
    @Override public void onCreate(Bundle args){start();}
    @Override public void onStart(){
        ExecutorService io=Executors.newSingleThreadExecutor();
        Bundle report=new Bundle();
        try {
            File sample=new File(getTargetContext().getCacheDir(),"export-test.mp4");
            try(InputStream in=getContext().getAssets().open("sample.mp4");OutputStream out=new FileOutputStream(sample)){
                byte[] bytes=new byte[65536];for(int n;(n=in.read(bytes))!=-1;)out.write(bytes,0,n);
            }
            String request="{\"duration\":8,\"rallies\":[{\"id\":\"a\",\"start\":0.5,\"end\":2,\"selected\":true},{\"id\":\"b\",\"start\":4.5,\"end\":7,\"selected\":true}]}";
            JSONArray segments=new JSONArray(new String(LocalVideo.plan(request.getBytes("UTF-8")),"UTF-8"));
            for(boolean cancel:new boolean[]{true,false}){
                BlockingQueue<String> results=new LinkedBlockingQueue<>();
                runOnMainSync(()->{
                    try {
                        MovieExport movie=new MovieExport(getTargetContext(),io,new MovieExport.Callback(){
                            public void progress(int percent){}
                            public void done(String message){results.offer(message);}
                        });
                        movie.start(Uri.fromFile(sample),segments);
                        if(cancel)movie.cancel();
                    }catch(Exception e){results.offer(e.toString());}
                });
                String status=results.poll(90,TimeUnit.SECONDS);
                if(status==null||!status.startsWith(cancel?"已取消":"已保存"))throw new IOException("status="+status);
            }
            report.putString("export","PASS");
        } catch(Throwable error){report.putString("export",error.toString());}
        finally {io.shutdown();finish(0,report);}
    }
}

package org.rallycut.trial;

import java.io.*;
import java.net.*;
import org.rallycut.engine.LocalVideo;

/** Only explicit HTTPS downloads. URLs are never persisted or logged. */
final class ModelStore {
    static final int SIZE = 1049912;
    interface Listener { void update(int bytes) throws InterruptedException; }
    interface Connect { HttpURLConnection open(URL url) throws IOException; }
    interface Verify { boolean matches(File file); }
    private final Connect connect;
    private final Verify verify;
    ModelStore() {
        this(url -> (HttpURLConnection)url.openConnection(),
             file -> LocalVideo.verifyModel(null,file.getAbsolutePath())==0);
    }
    ModelStore(Connect connect, Verify verify) { this.connect = connect; this.verify = verify; }

    // Only mirror public, immutable Hub paths. Never forward custom URLs, query
    // strings, credentials or signed redirect targets to a third party.
    static URL[] sources(URL source, boolean mirror) throws IOException {
        URL url=checked(source.toExternalForm());
        if(!mirror)return new URL[]{url};
        if(!url.getAuthority().equalsIgnoreCase("huggingface.co") || url.getQuery()!=null || url.getRef()!=null
                || !url.getPath().matches("/[A-Za-z0-9][A-Za-z0-9_.-]*/[A-Za-z0-9][A-Za-z0-9_.-]*/resolve/[0-9a-fA-F]{40}/([A-Za-z0-9_-][A-Za-z0-9_.-]*/)*[A-Za-z0-9_-][A-Za-z0-9_.-]*[.]onnx"))
            throw new IOException("镜像仅适用于公开的 Hugging Face 固定提交直链（40 位提交 ID，无查询参数）");
        return new URL[]{checked("https://hf-mirror.com"+url.getPath()),url};
    }

    static URL checked(String input) throws IOException {
        URL u = new URL(input);
        if (!u.getProtocol().equals("https") || u.getHost().isEmpty() || u.getUserInfo()!=null)
            throw new IOException("需要 HTTPS 模型直链");
        return u;
    }
    static void copy(InputStream in, File part, int offset, Listener listener) throws Exception {
        listener.update(offset);
        try (FileOutputStream out = new FileOutputStream(part, offset>0)) {
            byte[] buffer = new byte[65536]; int n;
            while ((n=in.read(buffer))!=-1) {
                if (n>SIZE-offset) throw new IOException("模型过大");
                out.write(buffer,0,n); offset+=n;
                listener.update(offset);
            }
            if (offset!=SIZE) throw new EOFException("文件不完整");
            out.getFD().sync();
        }
    }
    void download(URL source, boolean mirror, File part, Listener listener) throws Exception {
        URL[] routes=sources(source,mirror);
        for (int attempt=0;attempt<3;attempt++) {
            if (part.length()>=SIZE && !part.delete()) throw new IOException("无法清理临时文件");
            int offset=(int)part.length(); listener.update(offset);
            URL url=routes[Math.min(attempt,routes.length-1)];
            try {
                for(int hop=0;hop<6;hop++) {
                    HttpURLConnection c=connect.open(url);
                    try {
                        c.setInstanceFollowRedirects(false); c.setUseCaches(false);
                        c.setConnectTimeout(10000); c.setReadTimeout(10000);
                        c.setRequestProperty("Accept-Encoding","identity");
                        if(offset>0)c.setRequestProperty("Range","bytes="+offset+"-");
                        int code=c.getResponseCode();
                        if(code==301||code==302||code==303||code==307||code==308){
                            String location=c.getHeaderField("Location");
                            if(location==null)throw new IOException("重定向无地址");
                            url=checked(new URL(url,location).toExternalForm());continue;
                        }
                        if(code==200)offset=0;
                        else if(code!=206 || !("bytes "+offset+"-"+(SIZE-1)+"/"+SIZE).equals(c.getHeaderField("Content-Range"))){
                            if(code==416||code==206)part.delete();
                            throw new IOException("无效的模型响应");
                        }
                        long length=c.getContentLengthLong();
                        if(length>=0 && length!=SIZE-offset)throw new IOException("长度不符");
                        try(InputStream in=c.getInputStream()){copy(in,part,offset,listener);}
                        if(!verify.matches(part)){
                            part.delete();
                            throw new IOException("模型摘要不匹配");
                        }
                        return;
                    } finally {c.disconnect();}
                }
                throw new IOException("重定向过多");
            }catch(IOException failure){
                if(attempt==2)throw new IOException("下载失败，请检查网络和模型直链，或改用本地导入");
                Thread.sleep(400L<<attempt);
            }
        }
    }
    static void publish(File part,File target,String runtime,Listener listener)throws Exception{
        int code=LocalVideo.verifyModel(runtime,part.getAbsolutePath());
        if(code!=0){part.delete();throw new IOException(code==-2?"模型推理自检失败":"模型校验失败，请使用配套的 RallyBall-S1617.onnx");}
        listener.update(SIZE);
        if(!part.renameTo(target))throw new IOException("保存模型失败");
    }
}

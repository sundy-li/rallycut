package org.rallycut.trial;

import java.io.*;
import java.net.*;
import java.nio.file.Files;
import java.util.Arrays;

public class ModelStoreTest {
    public static void main(String[] args) throws Exception {
        File part = File.createTempFile("rallycut", ".part");
        byte[] bytes = new byte[ModelStore.SIZE];
        bytes[bytes.length-1] = 72;
        URL url = ModelStore.checked("https://example.invalid/RallyBall-S1617.onnx");
        int[] calls={0};
        ModelStore store = new ModelStore(u -> new HttpURLConnection(u) {
            final int attempt=calls[0]++;
            public void connect() {}
            public boolean usingProxy(){return false;}
            public void disconnect() {}
            public int getResponseCode(){return attempt==0?200:206;}
            public String getHeaderField(String key){return "Content-Range".equals(key)?"bytes 1234-"+(ModelStore.SIZE-1)+"/"+ModelStore.SIZE:null;}
            public InputStream getInputStream(){
                if(attempt==0)return new ByteArrayInputStream(bytes,0,1234);
                if(!"bytes=1234-".equals(getRequestProperty("Range")))throw new AssertionError();
                return new ByteArrayInputStream(bytes,1234,bytes.length-1234);
            }
        }, file -> true);
        try {
            store.download(url,false,part,n->{});
            if(calls[0]!=2 || !Arrays.equals(bytes,Files.readAllBytes(part.toPath())))throw new AssertionError();
            try {ModelStore.checked("http://example.invalid/");throw new AssertionError();}catch(IOException expected){}
            try {store.download(url,false,part,n->{throw new InterruptedException();});throw new AssertionError();}catch(InterruptedException expected){}
            String revision="a".repeat(40);
            URL hub=ModelStore.checked("https://huggingface.co/test/fixture/resolve/"+revision+"/RallyBall-S1617.onnx");
            for(String bad:new String[]{url.toString(),hub+"?token=example",hub.toString().replace(revision,"main"),hub.toString().replace(".co/",".co.invalid/")}){
                try{ ModelStore.sources(new URL(bad),true);throw new AssertionError(); }catch(IOException expected){}
            }
            java.util.List<String> hosts=new java.util.ArrayList<>();
            ModelStore fallback=new ModelStore(u -> new HttpURLConnection(u){
                public void connect(){} public void disconnect(){} public boolean usingProxy(){return false;}
                public int getResponseCode(){hosts.add(u.getHost());return 200;}
                public InputStream getInputStream(){return new ByteArrayInputStream(bytes);}
            },file -> hosts.size()==2);
            fallback.download(hub,true,part,n->{});
            if(!hosts.equals(Arrays.asList("hf-mirror.com","huggingface.co")))throw new AssertionError(hosts);
            System.out.println("resume, HTTPS, cancellation, digest fallback and URL isolation passed");
        } finally {part.delete();}
    }
}

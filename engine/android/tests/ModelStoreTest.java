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
        URL url = ModelStore.checked("https://example.invalid/BlurBall.onnx");
        int[] calls={0};
        ModelStore store = new ModelStore(u -> new HttpURLConnection(u) {
            final int attempt=calls[0]++;
            public void connect() {}
            public boolean usingProxy(){return false;}
            public void disconnect() {}
            public int getResponseCode(){return attempt==0?200:206;}
            public String getHeaderField(String key){return "Content-Range".equals(key)?"bytes 1234-5318182/5318183":null;}
            public InputStream getInputStream(){
                if(attempt==0)return new ByteArrayInputStream(bytes,0,1234);
                if(!"bytes=1234-".equals(getRequestProperty("Range")))throw new AssertionError();
                return new ByteArrayInputStream(bytes,1234,bytes.length-1234);
            }
        });
        try {
            store.download(url,part,n->{});
            if(calls[0]!=2 || !Arrays.equals(bytes,Files.readAllBytes(part.toPath())))throw new AssertionError();
            try {ModelStore.checked("http://example.invalid/");throw new AssertionError();}catch(IOException expected){}
            try {store.download(url,part,n->{throw new InterruptedException();});throw new AssertionError();}catch(InterruptedException expected){}
            System.out.println("resume, HTTPS, cancellation passed");
        } finally {part.delete();}
    }
}

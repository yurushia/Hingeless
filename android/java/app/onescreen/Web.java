package app.onescreen;

import java.io.IOException;
import java.io.InputStream;
import java.net.HttpURLConnection;
import java.net.URL;

/** Asking the internet, always over https. */
final class Web {
    interface Reader<T> {
        /** The length is -1 when it is not known. */
        T read(InputStream in, long length) throws IOException;
    }

    private static final int TIMEOUT = 15000;

    private Web() {
    }

    /** Slow. The place is what the player is told could not be reached. */
    static <T> T get(String address, String place, Reader<T> reader) throws IOException {
        if (!address.startsWith("https://")) {
            throw new IOException(place + " gave an unsafe address.");
        }
        HttpURLConnection connection = (HttpURLConnection) new URL(address).openConnection();
        connection.setConnectTimeout(TIMEOUT);
        connection.setReadTimeout(TIMEOUT);
        // Android's own would tell which device this is.
        connection.setRequestProperty("User-Agent", "Mozilla/5.0");
        try {
            int answer = connection.getResponseCode();
            if (answer == 404) {
                throw new java.io.FileNotFoundException(place + " does not have it.");
            } else if (answer != 200) {
                throw new IOException(answer == 403 || answer == 429 ? place + " is busy. Try again in an hour." : place + " answered with error " + answer + ".");
            }
            try (InputStream in = connection.getInputStream()) {
                return reader.read(in, connection.getContentLengthLong());
            }
        } catch (java.net.UnknownHostException | java.net.ConnectException | java.net.SocketTimeoutException e) {
            throw new IOException(place + " cannot be reached. Is this device online?");
        } finally {
            connection.disconnect();
        }
    }

    /** All of it, when it is not larger than this. */
    static byte[] bytes(InputStream in, int most) throws IOException {
        java.io.ByteArrayOutputStream all = new java.io.ByteArrayOutputStream();
        byte[] part = new byte[1 << 16];
        for (int count; (count = in.read(part)) > 0; ) {
            all.write(part, 0, count);
            if (all.size() > most) {
                throw new IOException("The answer is too large.");
            }
        }
        return all.toByteArray();
    }
}

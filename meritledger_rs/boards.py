"""The physical board(s) this app runs on, for miniframework's boardsafe.
Replacing a board is a deliberate edit to `mac`.
"""
from pathlib import Path

from boardsafe.boards import Board

ROOT = Path(__file__).resolve().parent

BOARDS = {
    's3': Board(
        id='s3', name='Waveshare ESP32-S3-Touch-LCD-1.47 (merit ledger)', app='meritledger', chip='esp32s3',
        target='xtensa-esp32s3-espidf', flash_size='16MB', bootloader_offset=0x0,
        hostname='meritledger.local', mac='28:84:85:b1:70:e4', target_dir='C:/tmp/mls3',
        binary='meritledger-s3', partitions='partitions.csv',
        web_dir='.embuild/web', root=ROOT, cert='meritledger', ca='certs/household-ca.crt'),
}
